//! Deserializes a block into any type implementing [`serde::Deserialize`].
//!
//! ```text
//! [Terrain]                        struct Terrain {
//! {                                    ids: String,
//!     IDS = temperate_grass            base_priority: i32,
//!     base_priority = 3                terrain_color: Option<[f32; 3]>,
//!     terrain_color = 0.4, 0.6, 0.3    variation: Vec<Variation>,
//!     [Variation] { ... }          }
//!     [Variation] { ... }
//! }
//! ```
//!
//! A key matches a struct field regardless of case, as in the game, and of
//! underscores, since the files are inconsistent about both (`IDS` for `ids`,
//! `DepthInfo` for `depth_info`). Fields and blocks are matched the same way,
//! a block by its kind. A map's keys ignore only case, since they are the
//! file's own names. Where a key repeats, a sequence field takes every
//! occurrence and any other field the first, like [`Block::value`].
//!
//! Values parse from their text: numbers, `true`/`false` (or `1`/`0`), unit
//! enum variants by name (matched like keys), and tuples or arrays from comma
//! separated lists. Text reads as display text or plain text by the field's
//! name, each refusing values written the other way
//! (`docs/spec/data.toml#reading-across-kinds`). Unknown keys are skipped
//! unless the type denies them. A float with a stray second decimal part,
//! such as `1.5.0`, reads as far as it's a number, as the game does.
//!
//! With [`Templates::deserialize`] every block is resolved against its
//! template before its contents are read, nested blocks included. A field
//! renamed to [`TEMPLATE_FIELD`] takes the name of the template its block
//! inherits from.
//!
//! [`Coverage`] deserializes the same way while counting which keys the
//! types read and which they skip.

use std::borrow::Cow;
use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::fmt;
use std::hash::{DefaultHasher, Hasher};
use std::rc::Rc;

use serde::de::{self, DeserializeOwned, IntoDeserializer, Visitor};

use crate::{Block, Field, Item, Templates, ValueKind, parse_bool};

/// Why a block didn't deserialize, with the line it happened at if known.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Error {
    pub line: Option<usize>,
    pub message: String,
    /// Whether it's a field the type requires that the block doesn't
    /// have, rather than a value that doesn't read.
    pub missing: bool,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.line {
            Some(line) => write!(f, "line {line}: {}", self.message),
            None => f.write_str(&self.message),
        }
    }
}

impl std::error::Error for Error {}

impl de::Error for Error {
    fn custom<T: fmt::Display>(msg: T) -> Self {
        Error {
            line: None,
            message: msg.to_string(),
            missing: false,
        }
    }

    fn missing_field(field: &'static str) -> Self {
        Error {
            missing: true,
            ..Self::custom(format_args!("missing field `{field}`"))
        }
    }
}

impl Error {
    fn new(line: usize, message: String) -> Self {
        Error {
            line: Some(line),
            message,
            missing: false,
        }
    }

    /// Attributes an error without a line to `line`.
    fn at(mut self, line: usize) -> Self {
        self.line.get_or_insert(line);
        self
    }
}

/// Deserializes a block's contents as written.
pub fn from_block<T: DeserializeOwned>(block: &Block) -> Result<T, Error> {
    T::deserialize(Node::Block(block, Ctx::top(block, None, None)))
}

impl Templates<'_> {
    /// Deserializes a block's contents with everything it inherits merged in.
    pub fn deserialize<T: DeserializeOwned>(&self, block: &Block) -> Result<T, Error> {
        T::deserialize(Node::Block(block, Ctx::top(block, Some(self), None)))
    }
}

/// How often each key was read or skipped, by the lower-case kinds of the
/// blocks it is in from the top-level block down, e.g. `thing/view/aspect`.
/// Only fields with values count, and none inside schema slots.
#[derive(Debug, Default, Clone)]
pub struct Coverage {
    keys: BTreeMap<(String, String), Count>,
}

/// How often a key was read and skipped.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Count {
    pub read: usize,
    pub unread: usize,
}

impl Coverage {
    /// Deserializes a block, with its inheritance resolved if `templates` are
    /// given, counting the keys the type reads and skips. Keys counted before
    /// an error stay counted.
    pub fn read<T: DeserializeOwned>(
        &mut self,
        block: &Block,
        templates: Option<&Templates>,
    ) -> Result<T, Error> {
        let cell = RefCell::new(std::mem::take(self));
        let value = T::deserialize(Node::Block(block, Ctx::top(block, templates, Some(&cell))));
        *self = cell.into_inner();
        value
    }

    /// Counts every key of a block that nothing reads.
    pub fn skip(&mut self, block: &Block, templates: Option<&Templates>) {
        self.unread(&path_of(block), block, templates);
    }

    /// Adds what `other` counted to this.
    pub fn add(&mut self, other: Coverage) {
        for (key, c) in other.keys {
            let count = self.keys.entry(key).or_default();
            count.read += c.read;
            count.unread += c.unread;
        }
    }

    /// The coverage of a block read as several types, each having counted
    /// it into one of `readings`: a key is read as often as the type that
    /// reads it most.
    pub fn union(readings: impl IntoIterator<Item = Coverage>) -> Coverage {
        let mut out = Coverage::default();
        for reading in readings {
            for (key, c) in reading.keys {
                let count = out.keys.entry(key).or_default();
                let seen = (count.read + count.unread).max(c.read + c.unread);
                count.read = count.read.max(c.read);
                count.unread = seen - count.read;
            }
        }
        out
    }

    /// `(path, key, count)` for every key seen, in order.
    pub fn keys(&self) -> impl Iterator<Item = (&str, &str, Count)> {
        self.keys
            .iter()
            .map(|((p, k), c)| (p.as_str(), k.as_str(), *c))
    }

    fn count(&mut self, path: &str, field: &Field, read: bool) {
        if field.value.is_none() {
            return;
        }
        let count = self
            .keys
            .entry((path.to_string(), field.key.to_ascii_lowercase()))
            .or_default();
        match read {
            true => count.read += 1,
            false => count.unread += 1,
        }
    }

    fn unread(&mut self, path: &str, block: &Block, templates: Option<&Templates>) {
        let resolved = (templates.filter(|t| t.parent(block).is_some())).map(|t| t.resolve(block));
        let block = resolved.as_ref().unwrap_or(block);
        for item in &block.items {
            match item {
                Item::Field(f) => self.count(path, f, false),
                Item::Block(b) if b.slot().is_none() => {
                    self.unread(&child_path(path, b), b, templates);
                }
                Item::Block(_) => {}
            }
        }
    }
}

/// A block's own part of a coverage path.
fn path_of(block: &Block) -> String {
    block.kind().unwrap_or("").to_ascii_lowercase()
}

fn child_path(path: &str, block: &Block) -> String {
    format!("{path}/{}", path_of(block))
}

/// The name of a struct field that takes the template its block names
/// (`Template=` or `Inherit=`), which no key in a file can match.
pub const TEMPLATE_FIELD: &str = "@template";

/// What deserializing carries down into nested blocks.
#[derive(Clone)]
struct Ctx<'a> {
    templates: Option<&'a Templates<'a>>,
    coverage: Option<&'a RefCell<Coverage>>,
    /// The coverage path of the block being read, or of the block holding
    /// the fields being read.
    path: Rc<str>,
}

impl<'a> Ctx<'a> {
    fn top(
        block: &Block,
        templates: Option<&'a Templates<'a>>,
        coverage: Option<&'a RefCell<Coverage>>,
    ) -> Self {
        Ctx {
            templates,
            coverage,
            path: path_of(block).into(),
        }
    }

    fn child(&self, block: &Block) -> Self {
        Ctx {
            path: child_path(&self.path, block).into(),
            ..self.clone()
        }
    }
}

/// Whether the game reads a field called `key` as display text, in the
/// block at the coverage `path`
/// (`docs/spec/data.toml#display-text-fields`).
fn is_display_text(key: &str, path: Option<&str>) -> bool {
    const NAMES: &[&str] = &[
        "name",
        "description",
        "editor_name",
        "text",
        "tooltip",
        "tooltip_name",
        "message",
        "game_message|*",
        "help_string",
        "format",
        "format_string",
        "staging_name",
        "true_name",
        "false_name",
        "debriefing_success",
        "debriefing_failure",
        "description_disabled",
        "cannot_upgrade_description",
        "upgrade_tooltip",
        "custom_preset_string",
        "button_save_text",
        "button_load_text",
        "observer_text",
        "refreshing_server_list",
        "launch_film_text",
        "launch_random_map_text",
        "launch_load_saved_mission_text",
        "launch_load_saved_game_text",
        "launch_load_map_text",
        "kingdom_option_observer_text",
        "player_option_open_text",
        "player_option_open_required_text",
        "player_option_closed_text",
        "player_option_closed_required_text",
        "team_option_none_text",
        "text_gamename",
        "text_mapsize",
        "text_players",
        "text_observersallowed",
        "text_teammanagement",
        "text_password",
        "text_language",
        "text_locale",
        "text_elapsed_time",
        "text_version",
        "text_status",
        "text_ping",
        "text_ms",
    ];
    // A banner's planes are the one place `name` is plain text.
    let plane = path.is_some_and(|p| p.eq_ignore_ascii_case("banner/plane"));
    // Matched as struct fields are, so whatever a type reads as one of
    // these is checked as one.
    let key = key.trim();
    NAMES.iter().any(|n| same_key(n, key)) && !(plane && same_key(key, "name"))
}

/// Folds case and underscores, so `DepthInfo`, `depthinfo` and `depth_info`
/// are the same key.
fn same_key(a: &str, b: &str) -> bool {
    // Compared lazily: deserializing calls this for every field of every
    // block, so allocating here dominated loading.
    fn fold(s: &str) -> impl Iterator<Item = u8> + '_ {
        let bytes = s.bytes().filter(|&c| c != b'_');
        bytes.map(|c| c.to_ascii_lowercase())
    }
    fold(a).eq(fold(b))
}

/// A block's items grouped by key, in the order each key first appears,
/// matched by [`same_key`] if `fold_underscores`, else by case alone. Found
/// through a hash of the folded key, as a string table's one block holds
/// thousands.
fn group(items: &[Item], fold_underscores: bool) -> Vec<(&str, Vec<&Item>)> {
    let same = |a: &str, b: &str| match fold_underscores {
        true => same_key(a, b),
        false => a.eq_ignore_ascii_case(b),
    };
    let hash = |k: &str| {
        let mut h = DefaultHasher::new();
        for c in k.bytes().filter(|&c| !(fold_underscores && c == b'_')) {
            h.write_u8(c.to_ascii_lowercase());
        }
        h.finish()
    };
    let mut groups: Vec<(&str, Vec<&Item>)> = Vec::new();
    // The first group whose key has each hash.
    let mut first: HashMap<u64, usize> = HashMap::new();
    for item in items {
        let k = key(item);
        let h = hash(k);
        let found = match first.get(&h) {
            Some(&i) if same(groups[i].0, k) => Some(i),
            // A different key with the same hash, too rare to index.
            Some(_) => groups.iter().position(|(g, _)| same(g, k)),
            None => None,
        };
        match found {
            Some(i) => groups[i].1.push(item),
            None => {
                first.entry(h).or_insert(groups.len());
                groups.push((k, vec![item]));
            }
        }
    }
    groups
}

fn key(item: &Item) -> &str {
    match item {
        Item::Field(f) => &f.key,
        Item::Block(b) => b.kind().unwrap_or(""),
    }
}

/// Something being deserialized.
#[derive(Clone)]
enum Node<'a> {
    Block(&'a Block, Ctx<'a>),
    Field(&'a Field),
    /// The items of a block sharing a key, at least one.
    Group(Vec<&'a Item>, Ctx<'a>),
}

impl<'a> Node<'a> {
    /// An item of the block `ctx` is reading.
    fn item(item: &'a Item, ctx: &Ctx<'a>) -> Self {
        match item {
            Item::Field(f) => Node::Field(f),
            Item::Block(b) => Node::Block(b, ctx.child(b)),
        }
    }

    fn line(&self) -> usize {
        match self {
            Node::Block(b, _) => b.line,
            Node::Field(f) => f.line,
            Node::Group(items, _) => match items[0] {
                Item::Field(f) => f.line,
                Item::Block(b) => b.line,
            },
        }
    }

    /// The single node a scalar or struct is read from: a group's first item.
    /// The group's other items go unread.
    fn first(self) -> Self {
        match self {
            Node::Group(items, ctx) => {
                tally(&items, &ctx, 1);
                Node::item(items[0], &ctx)
            }
            n => n,
        }
    }

    /// The field read as a scalar, if it has no value.
    fn valueless(&self) -> Option<&'a Field> {
        let field = match self {
            Node::Field(f) => Some(*f),
            Node::Group(items, _) => match items[0] {
                Item::Field(f) => Some(f),
                Item::Block(_) => None,
            },
            Node::Block(..) => None,
        };
        field.filter(|f| f.value.is_none())
    }

    /// A field's value, for parsing into a scalar.
    fn text(self, expected: &str) -> Result<(&'a str, usize), Error> {
        match self.first() {
            Node::Field(Field {
                value: Some(v),
                line,
                ..
            }) => Ok((v, *line)),
            n => Err(Error::new(
                n.line(),
                format!("expected {expected}, found {}", n.describe()),
            )),
        }
    }

    /// A text field's value, read as display text if its name is one the
    /// game reads that way and as plain text otherwise
    /// (`docs/spec/data.toml#reading-across-kinds`): display text must be
    /// quoted, plain text unquoted, and neither may be a number.
    fn text_field(self) -> Result<(&'a str, usize), Error> {
        let path = match &self {
            Node::Group(_, ctx) => Some(ctx.path.clone()),
            _ => None,
        };
        let node = self.first();
        let Node::Field(
            f @ Field {
                value: Some(value), ..
            },
        ) = node
        else {
            return node.text("text");
        };
        let display = is_display_text(&f.key, path.as_deref());
        let kind = f.kind().unwrap_or(ValueKind::Text);
        let fits = match display {
            true => kind == ValueKind::Quoted,
            false => matches!(kind, ValueKind::Text | ValueKind::Bool | ValueKind::List),
        };
        if !fits {
            let expected = if display { "display" } else { "plain" };
            return Err(Error::new(
                f.line,
                format!(
                    "expected {expected} text, found {} {value:?}",
                    kind.describe()
                ),
            ));
        }
        // Unquoted `null` is empty display text; as plain text it stays as
        // written, which readers already take for none.
        let null = display && !f.quoted && value.trim().eq_ignore_ascii_case("null");
        Ok((if null { "" } else { value }, f.line))
    }

    fn describe(&self) -> String {
        match self {
            Node::Block(b, _) => format!("block [{}]", b.kind().unwrap_or("")),
            Node::Field(f) if f.value.is_none() => format!("{} without a value", f.key),
            Node::Field(_) => "a value".into(),
            Node::Group(..) => "repeated keys".into(),
        }
    }

    fn parse<T>(self, expected: &str, read: fn(&str) -> Option<T>) -> Result<T, Error> {
        let (text, line) = self.unquoted(expected)?;
        read_scalar(text, expected, read).map_err(|e| e.at(line))
    }

    /// A field's value, for parsing into anything but text, which quoted
    /// text, or a value a type or template made text, never is.
    fn unquoted(self, expected: &str) -> Result<(&'a str, usize), Error> {
        let node = self.first();
        let typed = |f: &Field| f.ty.as_deref().and_then(ValueKind::of_type);
        if let Node::Field(f) = &node
            && (f.quoted || matches!(typed(f), Some(ValueKind::Text | ValueKind::Quoted)))
        {
            let text = f.value.as_deref().unwrap_or("");
            return Err(Error::new(
                f.line,
                format!("expected {expected}, found text {text:?}"),
            ));
        }
        node.text(expected)
    }

    /// Visits a block's items as a map, keyed by the matching name in
    /// `fields` where there is one. A struct's `fields` are all it reads; a
    /// map (`None`) reads everything.
    fn visit_block<'de, V: Visitor<'de>>(
        self,
        fields: Option<&[&str]>,
        visitor: V,
    ) -> Result<V::Value, Error> {
        let (block, ctx) = match self.first() {
            Node::Block(b, ctx) => (b, ctx),
            n => {
                return Err(Error::new(
                    n.line(),
                    format!("expected a block, found {}", n.describe()),
                ));
            }
        };
        // The template it names, before resolving drops the name.
        let named = (fields.is_some_and(|f| f.contains(&TEMPLATE_FIELD)))
            .then(|| crate::inherit::built_from(block))
            .flatten()
            .map(|name| Field {
                ty: None,
                key: TEMPLATE_FIELD.into(),
                value: Some(name.to_string()),
                quoted: false,
                line: block.line,
            });
        let block = &*resolved(ctx.templates, block)?;
        // Only a struct's own field names fold underscores: a map's keys are
        // what the file says, and `a_b` and `ab` are different ones.
        let mut groups = group(&block.items, fields.is_some());
        // A key both declared and given a value reads as its values.
        for (_, items) in &mut groups {
            let valued = |i: &&Item| !matches!(i, Item::Field(Field { value: None, .. }));
            if items.iter().any(valued) {
                items.retain(valued);
            }
        }
        let name = |k: &str| fields.and_then(|f| f.iter().find(|f| same_key(f, k)).copied());
        // Groups that are read are counted as they're read, when it's known
        // whether all of them or only the first is.
        for (k, items) in &groups {
            if fields.is_some() && name(k).is_none() {
                tally(items, &ctx, 0);
            }
        }
        let groups = groups.into_iter().map(|(k, items)| {
            let key = name(k).unwrap_or(k).to_string();
            (key, Node::Group(items, ctx.clone()))
        });
        // The resolved block lives only for this call, so the map access
        // owns what it hands out.
        let mut groups: Vec<(String, Node<'_>)> = groups.collect();
        if let Some(f) = &named {
            groups.push((TEMPLATE_FIELD.into(), Node::Field(f)));
        }
        let line = block.line;
        let mut map = de::value::MapDeserializer::new(groups.into_iter());
        let value = visitor.visit_map(&mut map).map_err(|e| e.at(line))?;
        map.end().map_err(|e| e.at(line))?;
        Ok(value)
    }
}

impl<'de> IntoDeserializer<'de, Error> for Node<'_> {
    type Deserializer = Self;

    fn into_deserializer(self) -> Self {
        self
    }
}

/// The scalar methods, the same for a field's value and a list element,
/// each reading the text with a parser that says whether it fits.
macro_rules! parse_scalars {
    () => {
        parse_scalars! {
            deserialize_bool visit_bool bool, "true or false", parse_bool;
            deserialize_i8 visit_i8 i8, "an integer", integer;
            deserialize_i16 visit_i16 i16, "an integer", integer;
            deserialize_i32 visit_i32 i32, "an integer", integer;
            deserialize_i64 visit_i64 i64, "an integer", integer;
            deserialize_i128 visit_i128 i128, "an integer", integer;
            deserialize_u8 visit_u8 u8, "an integer", integer;
            deserialize_u16 visit_u16 u16, "an integer", integer;
            deserialize_u32 visit_u32 u32, "an integer", integer;
            deserialize_u64 visit_u64 u64, "an integer", integer;
            deserialize_u128 visit_u128 u128, "an integer", integer;
            deserialize_f32 visit_f32 f32, "a number", float;
            deserialize_f64 visit_f64 f64, "a number", float;
            deserialize_char visit_char char, "a character", whole;
        }
    };
    ($($method:ident $visit:ident $ty:ty, $expected:literal, $read:ident;)*) => {
        $(fn $method<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Error> {
            visitor.$visit(self.parse::<$ty>($expected, $read)?)
        })*
    };
}

impl<'de> de::Deserializer<'de> for Node<'_> {
    type Error = Error;

    fn deserialize_any<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Error> {
        match self {
            Node::Group(ref items, _) if items.len() > 1 => self.deserialize_seq(visitor),
            n => match n.first() {
                Node::Field(Field { value: None, .. }) => visitor.visit_unit(),
                Node::Field(f) => visitor.visit_str(f.value.as_deref().unwrap_or_default()),
                n => n.deserialize_map(visitor),
            },
        }
    }

    parse_scalars!();

    fn deserialize_str<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Error> {
        visitor.visit_str(self.text_field()?.0)
    }

    fn deserialize_string<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Error> {
        self.deserialize_str(visitor)
    }

    fn deserialize_bytes<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Error> {
        visitor.visit_bytes(self.text_field()?.0.as_bytes())
    }

    fn deserialize_byte_buf<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Error> {
        self.deserialize_bytes(visitor)
    }

    /// Present, since a missing key never reaches the deserializer. A line
    /// naming a type but no value, left unset, refuses its block when read
    /// (`docs/spec/data.toml#text-into-template-number`); a bare key is
    /// `None`.
    fn deserialize_option<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Error> {
        if let Some(f) = self.valueless() {
            if let Some(ty) = &f.ty {
                return Err(Error::new(
                    f.line,
                    format!("{ty} {} is declared but given no value", f.key),
                ));
            }
            self.first();
            return visitor.visit_none();
        }
        visitor.visit_some(self)
    }

    fn deserialize_unit<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Error> {
        self.first();
        visitor.visit_unit()
    }

    fn deserialize_unit_struct<V: Visitor<'de>>(
        self,
        _name: &'static str,
        visitor: V,
    ) -> Result<V::Value, Error> {
        self.deserialize_unit(visitor)
    }

    fn deserialize_newtype_struct<V: Visitor<'de>>(
        self,
        _name: &'static str,
        visitor: V,
    ) -> Result<V::Value, Error> {
        visitor.visit_newtype_struct(self)
    }

    /// Every item of a repeated key.
    fn deserialize_seq<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Error> {
        let items = match self {
            Node::Group(items, ctx) => {
                tally(&items, &ctx, items.len());
                items.into_iter().map(|i| Node::item(i, &ctx)).collect()
            }
            n => vec![n],
        };
        let mut seq = de::value::SeqDeserializer::new(items.into_iter());
        let value = visitor.visit_seq(&mut seq)?;
        seq.end()?;
        Ok(value)
    }

    /// A comma separated list, e.g. `0.451, 0.604, 0.294`.
    fn deserialize_tuple<V: Visitor<'de>>(self, len: usize, visitor: V) -> Result<V::Value, Error> {
        let (text, line) = self.unquoted("a list")?;
        let parts: Vec<&str> = text.split(',').map(str::trim).collect();
        if parts.len() != len {
            return Err(Error::new(
                line,
                format!("expected {len} values, found {text:?}"),
            ));
        }
        let mut seq = de::value::SeqDeserializer::new(parts.into_iter().map(Scalar));
        let value = visitor.visit_seq(&mut seq).map_err(|e| e.at(line))?;
        seq.end()?;
        Ok(value)
    }

    fn deserialize_tuple_struct<V: Visitor<'de>>(
        self,
        _name: &'static str,
        len: usize,
        visitor: V,
    ) -> Result<V::Value, Error> {
        self.deserialize_tuple(len, visitor)
    }

    fn deserialize_map<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Error> {
        self.visit_block(None, visitor)
    }

    fn deserialize_struct<V: Visitor<'de>>(
        self,
        _name: &'static str,
        fields: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value, Error> {
        self.visit_block(Some(fields), visitor)
    }

    /// A unit variant named by the value.
    fn deserialize_enum<V: Visitor<'de>>(
        self,
        _name: &'static str,
        variants: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value, Error> {
        let (text, line) = self.text_field()?;
        let text = text.trim();
        let name = variants
            .iter()
            .find(|v| same_key(v, text))
            .copied()
            .unwrap_or(text);
        visitor
            .visit_enum(name.into_deserializer())
            .map_err(|e: Error| e.at(line))
    }

    fn deserialize_identifier<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Error> {
        self.deserialize_str(visitor)
    }

    /// Unknown keys, which [`Node::visit_block`] has already counted.
    fn deserialize_ignored_any<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Error> {
        visitor.visit_unit()
    }
}

/// Counts the items of a group of the block `ctx` is reading, the first
/// `read` of them as read. Blocks that are read count their own keys.
fn tally(items: &[&Item], ctx: &Ctx, read: usize) {
    let Some(coverage) = ctx.coverage else { return };
    let mut coverage = coverage.borrow_mut();
    for (i, item) in items.iter().enumerate() {
        match item {
            Item::Field(f) => coverage.count(&ctx.path, f, i < read),
            Item::Block(b) if i >= read && b.slot().is_none() => {
                coverage.unread(&child_path(&ctx.path, b), b, ctx.templates);
            }
            Item::Block(_) => {}
        }
    }
}

/// One element of a comma separated list.
struct Scalar<'a>(&'a str);

impl<'de> IntoDeserializer<'de, Error> for Scalar<'_> {
    type Deserializer = Self;

    fn into_deserializer(self) -> Self {
        self
    }
}

impl<'de> de::Deserializer<'de> for Scalar<'_> {
    type Error = Error;

    fn deserialize_any<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Error> {
        visitor.visit_str(self.0)
    }

    parse_scalars!();

    serde::forward_to_deserialize_any! {
        str string bytes byte_buf option unit
        unit_struct newtype_struct seq tuple tuple_struct map struct enum identifier ignored_any
    }
}

/// The block with what it inherits merged in, where it inherits anything,
/// or the error that makes the game refuse it.
fn resolved<'b>(templates: Option<&Templates>, block: &'b Block) -> Result<Cow<'b, Block>, Error> {
    match templates {
        Some(t) if t.parent(block).is_some() => t
            .try_resolve(block)
            .map(Cow::Owned)
            .map_err(|e| Error::new(block.line, e)),
        _ => Ok(Cow::Borrowed(block)),
    }
}

fn whole<T: std::str::FromStr>(text: &str) -> Option<T> {
    text.parse().ok()
}

/// A whole number, where a `%` makes no difference.
fn integer<T: std::str::FromStr>(text: &str) -> Option<T> {
    whole(&text.replace('%', ""))
}

/// A number that may have a fraction: as [`whole`] reads it, divided by 100
/// where the text has a `%`. Where `text` is a number followed by more
/// digits and points, as in the typo `1.5.0`, the number, which is what the
/// game reads. Other trailing text, such as a unit, still fails.
fn float<T: Fraction>(text: &str) -> Option<T> {
    let percent = text.contains('%');
    let text = text.replace('%', "");
    let text = text.trim();
    // C's float suffix, as in `1.0f`, which the game reads as the number.
    let text = match text.strip_suffix(['f', 'F']) {
        Some(n) if n.ends_with(|c: char| c.is_ascii_digit() || c == '.') => n,
        _ => text,
    };
    // Rust reads `inf`, `infinity`, `nan` and exponents like `1e5`, which
    // the game takes for text.
    if text.contains(|c: char| c.is_ascii_alphabetic()) {
        return None;
    }
    let n: T = whole(text).or_else(|| {
        let digits = |t: &str| t.find(|c: char| !c.is_ascii_digit()).unwrap_or(t.len());
        let sign = usize::from(text.starts_with(['+', '-']));
        let mut end = sign + digits(&text[sign..]);
        if text[end..].starts_with('.') {
            end += 1 + digits(&text[end + 1..]);
        }
        let rest = &text[end..];
        let typo = rest.starts_with('.') && rest.chars().all(|c| c == '.' || c.is_ascii_digit());
        if typo { whole(&text[..end]) } else { None }
    })?;
    Some(if percent { n.hundredth() } else { n })
}

/// A number type with fractions.
trait Fraction: std::str::FromStr {
    fn hundredth(self) -> Self;
}

impl Fraction for f32 {
    fn hundredth(self) -> Self {
        self / 100.0
    }
}

impl Fraction for f64 {
    fn hundredth(self) -> Self {
        self / 100.0
    }
}

impl Scalar<'_> {
    /// As [`Node::parse`], so [`parse_scalars`] can call either.
    fn parse<T>(&self, expected: &str, read: fn(&str) -> Option<T>) -> Result<T, Error> {
        read_scalar(self.0, expected, read)
    }
}

/// Reads a scalar's text, trimmed, or says what was expected instead.
fn read_scalar<T>(text: &str, expected: &str, read: fn(&str) -> Option<T>) -> Result<T, Error> {
    read(text.trim())
        .ok_or_else(|| de::Error::custom(format!("expected {expected}, found {text:?}")))
}

#[cfg(test)]
mod tests {
    use serde::Deserialize;

    use super::*;
    use crate::parse;

    #[derive(Debug, Deserialize, PartialEq)]
    struct Terrain {
        ids: String,
        #[serde(default)]
        base_priority: i32,
        terrain_color: Option<[f32; 3]>,
        #[serde(default)]
        variation: Vec<Variation>,
        depth_info: Option<DepthInfo>,
    }

    #[derive(Debug, Deserialize, PartialEq)]
    struct Variation {
        texture: String,
        #[serde(default)]
        blend: bool,
    }

    #[derive(Debug, Deserialize, PartialEq)]
    struct DepthInfo {
        depth: f32,
        kind: Kind,
    }

    #[derive(Debug, Deserialize, PartialEq)]
    enum Kind {
        Shallow,
        DeepWater,
    }

    fn count(read: usize, unread: usize) -> Count {
        Count { read, unread }
    }

    fn first(text: &str) -> Block {
        parse(text).root.blocks().next().unwrap().clone()
    }

    #[test]
    fn matches_keys_ignoring_case_and_underscores() {
        let block = first(
            "[Terrain]\n{\nIDS = grass\nBase_Priority = 3\nterrain_color = 0.5, 1, 0.25\n\
             unknown = x\n[Variation]\ntexture = a.dds\nblend = TRUE\n[Variation]\ntexture = b.dds\n\
             [DepthInfo]\ndepth = 2\nkind = deep_water\n}",
        );
        let t: Terrain = from_block(&block).unwrap();
        assert_eq!(
            t,
            Terrain {
                ids: "grass".into(),
                base_priority: 3,
                terrain_color: Some([0.5, 1.0, 0.25]),
                variation: vec![
                    Variation {
                        texture: "a.dds".into(),
                        blend: true
                    },
                    Variation {
                        texture: "b.dds".into(),
                        blend: false
                    },
                ],
                depth_info: Some(DepthInfo {
                    depth: 2.0,
                    kind: Kind::DeepWater
                }),
            }
        );
    }

    #[test]
    fn reads_any_scalar_as_a_value_or_in_a_list() {
        #[derive(Debug, Deserialize, PartialEq)]
        struct Mixed {
            list: (bool, u8, i128, char),
            wide: u128,
            flag: bool,
        }
        let block = first("[Mixed]\nlist = TRUE, 7, -3, x\nwide = 5\nflag = 0\n");
        let m: Mixed = from_block(&block).unwrap();
        assert_eq!((m.list, m.wide, m.flag), ((true, 7, -3, 'x'), 5, false));
        let err = from_block::<Mixed>(&first("[Mixed]\nlist = yes, 7, -3, x\n")).unwrap_err();
        assert_eq!(
            err.to_string(),
            "line 2: expected true or false, found \"yes\""
        );
    }

    #[test]
    fn reads_numbers_as_far_as_they_go() {
        #[derive(Debug, Deserialize)]
        struct Info {
            offset: [f32; 2],
            depth: f64,
            count: Option<u8>,
        }
        let block = first("[Info]\noffset = 2.5, 1.5.0\ndepth = -3.25.1.0\n");
        let i: Info = from_block(&block).unwrap();
        assert_eq!((i.offset, i.depth, i.count), ([2.5, 1.5], -3.25, None));

        // C's float suffix is part of the number.
        for (depth, want) in [("1.0f", 1.0), ("2F", 2.0), ("-.5f", -0.5)] {
            let block = first(&format!("[Info]\noffset = 0, 0\ndepth = {depth}\n"));
            assert_eq!(from_block::<Info>(&block).unwrap().depth, want, "{depth}");
        }

        // Other trailing text is no typo, and words aren't infinities.
        for depth in [
            "3m", "Infantry", "nano", "inf", "-inf", "infinity", "NaN", "f",
        ] {
            let block = first(&format!("[Info]\noffset = 0, 0\ndepth = {depth}\n"));
            assert!(from_block::<Info>(&block).is_err(), "{depth}");
        }

        // Integers stay whole, so one too big isn't cut short.
        let block = first("[Info]\noffset = 0, 0\ndepth = 0\ncount = 300\n");
        assert!(from_block::<Info>(&block).is_err());
        let block = first("[Info]\noffset = x, 0\ndepth = 0\n");
        assert!(from_block::<Info>(&block).is_err());
    }

    #[test]
    fn percents_divide_only_fractions() {
        #[derive(Debug, Deserialize)]
        struct Sound {
            volume: f32,
            pitch: [f32; 2],
            count: u32,
        }
        let read = |text: &str| from_block::<Sound>(&first(text)).unwrap();
        let s = read("[Sound]\nvolume = 80%\npitch = -5%, 10\ncount = 3%\n");
        assert_eq!((s.volume, s.pitch, s.count), (0.8, [-0.05, 10.0], 3));
        let s = read("[Sound]\nvolume = 80\npitch = 0.5, 1.5.0%\ncount = 3\n");
        assert_eq!((s.volume, s.pitch, s.count), (80.0, [0.5, 0.015], 3));
    }

    #[test]
    fn takes_the_first_of_a_repeated_key() {
        let block = first("[Terrain]\nids = a\nids = b\n");
        let t: Terrain = from_block(&block).unwrap();
        assert_eq!(t.ids, "a");
        assert_eq!(t.terrain_color, None);
    }

    #[test]
    fn reports_the_line() {
        let block = first("[Terrain]\n{\nids = a\nbase_priority = high\n}");
        let err = from_block::<Terrain>(&block).unwrap_err();
        assert_eq!(
            err.to_string(),
            "line 4: expected an integer, found \"high\""
        );

        let block = first("[Terrain]\n{\nterrain_color = 1, 2\n}");
        let err = from_block::<Terrain>(&block).unwrap_err();
        assert_eq!(err.to_string(), "line 3: expected 3 values, found \"1, 2\"");

        let block = first("\n[Terrain]\n{\n}");
        let err = from_block::<Terrain>(&block).unwrap_err();
        assert_eq!(err.to_string(), "line 2: missing field `ids`");
    }

    #[test]
    fn resolves_templates_of_nested_blocks() {
        let parsed = parse(
            "[Template Base]\n{\nids = base\nbase_priority = 1\n[Variation Template=Tex]\n}\n\
             [Template Tex]\n{\ntexture = t.dds\n}\n\
             [Terrain Template=Base]\n{\nbase_priority = 2\n}",
        );
        let templates = Templates::new([&parsed.root]);
        let terrain = parsed.root.blocks_of("Terrain").next().unwrap();
        let t: Terrain = templates.deserialize(terrain).unwrap();
        assert_eq!(t.ids, "base");
        assert_eq!(t.base_priority, 2);
        assert_eq!(
            t.variation,
            vec![Variation {
                texture: "t.dds".into(),
                blend: false
            }]
        );
        assert!(from_block::<Terrain>(terrain).is_err());
    }

    #[test]
    fn a_block_tells_the_template_it_names() {
        #[derive(Deserialize)]
        struct Named {
            #[serde(rename = "@template")]
            template: Option<String>,
            #[serde(default)]
            variation: Vec<Named>,
        }
        let parsed = parse(
            "[Template Tex]\n{\ntexture = t.dds\n}\n\
             [Template Base]\n{\n[Variation Template=Tex]\n}\n\
             [Terrain Template=Base]\n{\n[Variation Template=tex]\n}\n[Terrain]\n{\n}",
        );
        let templates = Templates::new([&parsed.root]);
        let mut terrains = parsed.root.blocks_of("Terrain");
        let named: Named = templates.deserialize(terrains.next().unwrap()).unwrap();
        assert_eq!(named.template.as_deref(), Some("Base"));
        let inner: Vec<_> = named
            .variation
            .iter()
            .map(|v| v.template.as_deref())
            .collect();
        assert!(
            inner
                .iter()
                .all(|t| t.is_some_and(|t| t.eq_ignore_ascii_case("tex")))
        );
        assert!(!inner.is_empty());
        let plain: Named = templates.deserialize(terrains.next().unwrap()).unwrap();
        assert_eq!(plain.template, None);
    }

    #[test]
    fn counts_read_and_skipped_keys() {
        let parsed = parse(
            "[Template Tex]\n{\ntexture = t.dds\nshine = 1\n}\n\
             [Terrain]\n{\nids = a\ncolour = red\ndeclared\n[Variation Template=Tex]\n\
             [Sound]\n{\nfile = x.wav\n[list Slot]\n{\ndefault = 1\n}\n}\n}",
        );
        let templates = Templates::new([&parsed.root]);
        let terrain = parsed.root.blocks_of("Terrain").next().unwrap();
        let mut coverage = Coverage::default();
        coverage.read::<Terrain>(terrain, Some(&templates)).unwrap();
        coverage.skip(terrain, None);
        assert_eq!(
            coverage.keys().collect::<Vec<_>>(),
            vec![
                ("terrain", "colour", count(0, 2)),
                ("terrain", "ids", count(1, 1)),
                ("terrain/sound", "file", count(0, 2)),
                ("terrain/variation", "shine", count(0, 1)),
                ("terrain/variation", "texture", count(1, 0)),
            ]
        );
    }

    #[test]
    fn a_block_read_as_two_types_counts_each_key_once() {
        #[derive(Deserialize)]
        #[allow(dead_code)]
        struct A {
            ids: String,
        }
        #[derive(Deserialize)]
        #[allow(dead_code)]
        struct B {
            ids: String,
            kind: String,
        }
        let block = first("[T]\n{\nids = a\nkind = b\nextra = c\n}");
        let reading = |read: fn(&mut Coverage, &Block)| {
            let mut c = Coverage::default();
            read(&mut c, &block);
            c
        };
        let a = reading(|c, b| drop(c.read::<A>(b, None)));
        let b = reading(|c, b| drop(c.read::<B>(b, None)));
        let mut total = Coverage::default();
        total.add(Coverage::union([a, b]));
        assert_eq!(
            total.keys().collect::<Vec<_>>(),
            vec![
                ("t", "extra", count(0, 1)),
                ("t", "ids", count(1, 0)),
                ("t", "kind", count(1, 0)),
            ]
        );
    }

    #[test]
    fn map_keys_keep_their_underscores() {
        let block = first(
            "[Text]\nhires_texas__name = Cannon\nhires_texas_name = Texas\nHIRES_TEXAS_NAME = again\n",
        );
        let text: BTreeMap<String, String> = from_block(&block).unwrap();
        assert_eq!(
            text.into_iter().collect::<Vec<_>>(),
            [
                ("hires_texas__name".to_string(), "Cannon".to_string()),
                ("hires_texas_name".to_string(), "Texas".to_string()),
            ]
        );
    }

    #[test]
    fn counts_only_the_first_of_a_repeated_key_a_field_takes() {
        #[derive(Deserialize)]
        #[allow(dead_code)]
        struct T {
            ids: String,
            depth_info: Option<DepthInfo>,
        }
        let block = first(
            "[T]\n{\nids = a\nids = b\n[DepthInfo]\ndepth = 1\nkind = Shallow\n\
             [DepthInfo]\ndepth = 2\nkind = Shallow\nextra = 3\n}",
        );
        let mut coverage = Coverage::default();
        coverage.read::<T>(&block, None).unwrap();
        assert_eq!(
            coverage.keys().collect::<Vec<_>>(),
            vec![
                ("t", "ids", count(1, 1)),
                ("t/depthinfo", "depth", count(1, 1)),
                ("t/depthinfo", "extra", count(0, 1)),
                ("t/depthinfo", "kind", count(1, 1)),
            ]
        );
    }

    #[test]
    fn a_declared_key_reads_its_later_values() {
        #[derive(Deserialize)]
        struct T {
            v: Option<Vec<i32>>,
            w: Option<i32>,
        }
        let t: T = from_block(&first("[T]\nint v\nint v = 3\nint v = 4\nw\n")).unwrap();
        assert_eq!((t.v, t.w), (Some(vec![3, 4]), None));
    }

    #[test]
    fn a_declared_key_left_unset_refuses_its_block_when_read() {
        #[derive(Debug, Deserialize)]
        struct T {
            #[allow(dead_code)]
            w: Option<i32>,
        }
        let read = |text: &str| from_block::<T>(&first(text)).map_err(|e| e.line);
        assert_eq!(read("[T]\nint w\n").unwrap_err(), Some(2));
        // Unless set, there or by a block over the template declaring it.
        assert!(read("[T]\nint w\nw = 3\n").is_ok());
        let parsed = parse("[Template B]\n{\nstring ids\n}\n[T Template=B]\n{\n}\n");
        let templates = Templates::new([&parsed.root]);
        let block = parsed.root.blocks().find(|b| b.name().is_none()).unwrap();
        assert!(templates.deserialize::<Named>(block).is_err());
    }

    #[derive(Debug, Deserialize)]
    struct Named {
        name: Option<String>,
        ids: Option<String>,
    }

    /// What a block reads as, resolved against templates in the same text,
    /// or the error.
    fn named(text: &str) -> Result<(Option<String>, Option<String>), String> {
        let parsed = parse(text);
        let templates = Templates::new([&parsed.root]);
        let block = parsed.root.blocks().find(|b| b.name().is_none()).unwrap();
        let n: Named = templates.deserialize(block).map_err(|e| e.message)?;
        Ok((n.name, n.ids))
    }

    #[test]
    fn display_text_must_be_quoted() {
        let name = |v: &str| named(&format!("[T]\n{{\nname = {v}\n}}")).map(|n| n.0.unwrap());
        assert_eq!(name("\"#tank_name\""), Ok("#tank_name".into()));
        for v in ["Tank", "5", "null"] {
            assert!(name(v).is_err(), "{v}");
        }
        // Wherever a field of that name is read.
        #[derive(Debug, Deserialize)]
        struct Button {
            tooltip: String,
        }
        let button = |v: &str| from_block::<Button>(&first(&format!("[B]\n{{\ntooltip = {v}\n}}")));
        assert!(button("Go").is_err());
        assert_eq!(button("\"Go\"").unwrap().tooltip, "Go");
    }

    #[test]
    fn plain_text_must_be_unquoted_and_not_a_number() {
        let ids = |v: &str| named(&format!("[T]\n{{\n{v}\n}}")).map(|n| n.1.unwrap());
        assert_eq!(ids("ids = tank"), Ok("tank".into()));
        assert_eq!(ids("ids = TRUE"), Ok("TRUE".into()));
        assert_eq!(ids("ids = null"), Ok("null".into()));
        assert_eq!(ids("string ids = 5"), Ok("5".into()));
        for v in ["ids = \"tank\"", "ids = 5", "ids = 2.5"] {
            assert!(ids(v).is_err(), "{v}");
        }
    }

    #[test]
    fn a_banners_planes_name_is_plain_text() {
        #[derive(Deserialize)]
        struct Banner {
            plane: Named,
        }
        let read = |v: &str| {
            let block = first(&format!("[Banner]\n{{\n[Plane]\n{{\nname = {v}\n}}\n}}"));
            from_block::<Banner>(&block).map(|b| b.plane.name.unwrap())
        };
        assert_eq!(read("DecalPlane").unwrap(), "DecalPlane");
        assert!(read("\"DecalPlane\"").is_err());
    }

    #[test]
    fn a_localized_template_line_makes_null_and_numbers_display_text() {
        let template = "[Template Base]\n{\nlocalized name = null\nstring ids\n}\n";
        let read = |v: &str| {
            named(&format!(
                "{template}[T Template=Base]\n{{\nids = t\n{v}\n}}"
            ))
        };
        assert_eq!(read("name = null").unwrap().0.as_deref(), Some(""));
        assert_eq!(read("name = 5").unwrap().0.as_deref(), Some("5"));
        // The template's own `null` is empty display text too.
        assert_eq!(read("").unwrap().0.as_deref(), Some(""));
    }

    #[test]
    fn a_valueless_string_template_line_makes_numbers_plain_text() {
        #[derive(Debug, Deserialize)]
        struct Counted {
            #[allow(dead_code)]
            ids: i32,
        }
        let text = "[Template Base]\n{\nstring ids\n}\n[T Template=Base]\n{\nids = 1\n}\n";
        assert_eq!(named(text).unwrap().1.as_deref(), Some("1"));
        // So it's no longer a number.
        let parsed = parse(text);
        let templates = Templates::new([&parsed.root]);
        let block = parsed.root.blocks().find(|b| b.name().is_none()).unwrap();
        assert!(templates.deserialize::<Counted>(block).is_err());
    }

    #[test]
    fn a_list_sections_lines_type_its_entries() {
        #[derive(Debug, Deserialize)]
        struct Campaign {
            mission: Vec<Mission>,
        }
        #[derive(Debug, Deserialize)]
        struct Mission {
            debriefing_success: String,
        }
        let parsed = parse(
            "[Template Base]\n{\n[list Mission]\n{\nlocalized debriefing_success\n}\n}\n\
             [Campaign Template=Base]\n{\n[Mission]\n{\ndebriefing_success = null\n}\n\
             [Mission]\n{\ndebriefing_success = 5\n}\n}\n",
        );
        let templates = Templates::new([&parsed.root]);
        let block = parsed.root.blocks_of("Campaign").next().unwrap();
        let c: Campaign = templates.deserialize(block).unwrap();
        let read: Vec<_> = c
            .mission
            .iter()
            .map(|m| m.debriefing_success.as_str())
            .collect();
        assert_eq!(read, ["", "5"]);
        // Without the template, both are plain text where display text is read.
        assert!(from_block::<Campaign>(block).is_err());
    }
}
