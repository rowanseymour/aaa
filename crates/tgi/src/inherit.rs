//! Template inheritance: a block's `Template=` or `Inherit=` attribute names a
//! `[Template <Name>]` block whose contents it builds on, and that template
//! may name a parent of its own.
//!
//! A child's field replaces the inherited field with the same key. A child's
//! block merges into the inherited block of the same kind, recursively,
//! except for kinds the schema files declare as lists, whose blocks are
//! added after the inherited ones, each merged over the list's own section
//! as a nested block is over the block it merges into. Blocks nested in the
//! result keep their own `Template=`, to be resolved in turn if needed,
//! except where a child's block names a different template from the block
//! it merges into: then its template's fields override the inherited
//! block's, so both are resolved first. A child's block naming the same
//! template as the block it merges into, or none, takes only the inherited
//! block's fields: the inherited block already holds what that template
//! gives, under its own fields.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use crate::{Block, Field, Item, ValueKind};

type ByName<'a> = HashMap<String, &'a Block>;

/// Where resolving a block has got to.
#[derive(Default)]
struct Merging {
    /// The template pairs being merged by re-templated nested blocks (see
    /// [`Templates::merge`]), outermost first.
    active: Vec<(String, String)>,
    /// Why the game refuses the block, once that's found.
    refused: Option<String>,
    /// Why the game rejects the block's whole file, once that's found.
    rejected: Option<String>,
}

/// The `[Template]` blocks of a set of files, by name.
pub struct Templates<'a> {
    /// By lower-case name; the first of duplicate names wins.
    by_name: ByName<'a>,
    /// Templates that other files lend, which `by_name` never shares a name
    /// with.
    shared: Arc<ByName<'a>>,
    /// Lower-case kinds declared as lists.
    lists: Arc<HashSet<String>>,
}

impl<'a> Templates<'a> {
    /// Indexes the templates and list declarations in the given documents.
    pub fn new(roots: impl IntoIterator<Item = &'a Block>) -> Self {
        let mut by_name = HashMap::new();
        let mut lists = HashSet::new();
        for root in roots {
            for (name, b) in templates_of(root) {
                by_name.entry(name).or_insert(b);
            }
            find_lists(root, &mut lists);
        }
        Templates {
            by_name,
            shared: Arc::default(),
            lists: Arc::new(lists),
        }
    }

    /// For each file in load order, the templates it can see, as the game
    /// reads them: its own, plus those of earlier files that hold only
    /// templates. `None` for a file that redefines a template it can see, or
    /// defines one twice, which the game rejects whole.
    pub fn scoped(roots: impl IntoIterator<Item = &'a Block>) -> Vec<Option<Self>> {
        let roots: Vec<&Block> = roots.into_iter().collect();
        let mut lists = HashSet::new();
        for root in &roots {
            find_lists(root, &mut lists);
        }
        let lists = Arc::new(lists);
        let mut shared: Arc<ByName> = Arc::default();
        let mut out = Vec::with_capacity(roots.len());
        for root in roots {
            let mut by_name = HashMap::new();
            let clash = templates_of(root)
                .any(|(name, b)| shared.contains_key(&name) || by_name.insert(name, b).is_some());
            if clash {
                out.push(None);
                continue;
            }
            if Self::shared_by(root) && !by_name.is_empty() {
                let mut grown = (*shared).clone();
                grown.extend(by_name.iter().map(|(k, v)| (k.clone(), *v)));
                shared = Arc::new(grown);
            }
            out.push(Some(Templates {
                by_name,
                shared: shared.clone(),
                lists: lists.clone(),
            }));
        }
        out
    }

    /// Whether these and `other` count the same kinds as lists, which
    /// [`Templates::scoped`] finds across all the files it's given.
    pub fn same_lists(&self, other: &Templates) -> bool {
        self.lists == other.lists
    }

    /// Whether a file's templates are seen by the files after it: it holds
    /// templates and nothing else.
    pub fn shared_by(root: &Block) -> bool {
        let template = |b: &Block| b.kind().is_some_and(|k| k.eq_ignore_ascii_case("Template"));
        root.blocks().next().is_some() && root.blocks().all(template)
    }

    /// A template by name, case-insensitive.
    pub fn get(&self, name: &str) -> Option<&'a Block> {
        let name = name.to_ascii_lowercase();
        self.by_name
            .get(&name)
            .or_else(|| self.shared.get(&name))
            .copied()
    }

    /// The template a block inherits from, if it names one that exists.
    pub fn parent(&self, block: &Block) -> Option<&'a Block> {
        self.get(template(block)?)
    }

    /// The lower-case names of the templates a block inherits from, nearest
    /// first, as far as the chain goes: to a missing template or one already
    /// visited. A block [resolved whole](Templates::resolve_deep) counts the
    /// templates it was built from.
    pub fn lineage(&self, block: &Block) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        let mut at = block;
        while let Some(name) = built_from(at).map(str::to_ascii_lowercase)
            && !out.contains(&name)
        {
            let parent = self.get(&name);
            out.push(name);
            match parent {
                Some(parent) => at = parent,
                None => break,
            }
        }
        out
    }

    /// The block with everything it and every section in it inherits
    /// merged in, the template each named kept only as what it was built
    /// from, so that reading it again merges nothing more in but still
    /// knows the name. Or why the game refuses it, as
    /// [`Templates::try_resolve`] says.
    pub fn resolve_deep(&self, block: &Block) -> Result<Block, String> {
        let mut out = match self.parent(block) {
            Some(_) => self.try_resolve(block)?,
            None => block.clone(),
        };
        if let Some(name) = template(block) {
            out.resolved_from = Some(name.to_string());
        }
        out.header.attrs.retain(|(k, _)| !is_template_attr(k));
        for item in &mut out.items {
            if let Item::Block(b) = item {
                *b = self.resolve_deep(b)?;
            }
        }
        Ok(out)
    }

    /// The block with everything it inherits merged in. The chain stops at a
    /// missing template or one already visited.
    pub fn resolve(&self, block: &Block) -> Block {
        self.resolve_in(block, &mut Merging::default())
    }

    /// As [`Templates::resolve`], or why the game refuses the block: a nested
    /// block naming a template that neither is nor descends from the one the
    /// block it merges into was built from.
    pub fn try_resolve(&self, block: &Block) -> Result<Block, String> {
        let mut merging = Merging::default();
        let out = self.resolve_in(block, &mut merging);
        merging.refused.map_or(Ok(out), Err)
    }

    /// Why the game rejects the whole file holding `block`: a value it
    /// gives a field its template holds that can't be the kind of value
    /// the template's is, here or in any section nested in it.
    pub fn rejection(&self, block: &Block) -> Option<String> {
        let mut merging = Merging::default();
        self.reject_in(block, &mut merging);
        merging.rejected
    }

    fn reject_in(&self, block: &Block, merging: &mut Merging) {
        let resolved = self.resolve_in(block, merging);
        for b in resolved.blocks() {
            if merging.rejected.is_some() {
                return;
            }
            self.reject_in(b, merging);
        }
    }

    fn resolve_in(&self, block: &Block, merging: &mut Merging) -> Block {
        let mut chain = vec![block];
        while let Some(p) = self.parent(chain[chain.len() - 1]) {
            if chain.iter().any(|&b| std::ptr::eq(b, p)) {
                break;
            }
            chain.push(p);
        }
        let mut out = Block {
            header: block.header.clone(),
            items: Vec::new(),
            braced: block.braced,
            line: block.line,
            resolved_from: block.resolved_from.clone(),
        };
        for b in chain.iter().rev() {
            self.merge(&mut out.items, &b.items, false, false, None, merging);
        }
        out
    }

    /// Merges `items` over `into`. With `shared`, list blocks already in
    /// `into` aren't added again, as both sides may have them from a
    /// template they have in common.
    ///
    /// A nested block that names another template than the one it merges
    /// into has both resolved first, and resolving them can come back to the
    /// same pair of templates (`[Template A Template=B]` holding
    /// `[View Template=X]` where B holds `[View Template=A]`). A pair already
    /// being merged is merged as plain blocks instead, which ends the cycle;
    /// a template met again under a different pair is fine and common.
    ///
    /// `brought` is the template the section `into` belongs to brings
    /// without having been resolved into it yet, whose list sections make
    /// entries of the same kind lists too.
    ///
    /// `checked` is for a re-templated block's resolved `items`, whose own
    /// sections were checked against its own template already, though the
    /// sections nested in them weren't.
    fn merge(
        &self,
        into: &mut Vec<Item>,
        items: &[Item],
        shared: bool,
        checked: bool,
        brought: Option<&str>,
        merging: &mut Merging,
    ) {
        // Only inherited items are overridden, so a block may repeat a key.
        let inherited = into.len();
        // Sections written here that the template has, as one written twice
        // rejects its file (`docs/spec/data.toml#repeated-section`).
        let mut written: Vec<&Block> = Vec::new();
        for item in items {
            let list = self.is_list(item, &into[..inherited], brought);
            if let Item::Block(b) = item
                && !list
                && !checked
                && has_section(&into[..inherited], b)
            {
                if written.iter().any(|w| same_section(w, b)) {
                    merging.rejected.get_or_insert_with(|| {
                        format!(
                            "[{}] at line {} is written twice, and its template doesn't make it a list",
                            b.kind().unwrap_or(""),
                            b.line
                        )
                    });
                }
                written.push(b);
            }
            let existing = match list {
                true => None,
                false => into[..inherited].iter().position(|e| overrides(item, e)),
            };
            if existing.is_none() && shared && matches!(item, Item::Block(_)) && into.contains(item)
            {
                continue;
            }
            // A section of this kind declared alongside, whose template the
            // inherited one takes when it names none.
            let declared = match item {
                Item::Block(b) if existing.is_some() => {
                    slot_template(&into[..inherited], b).map(str::to_string)
                }
                _ => None,
            };
            match (existing.map(|i| &mut into[i]), item) {
                (Some(Item::Block(e)), Item::Block(b)) => {
                    self.merge_block(e, b, shared, declared.as_deref(), merging)
                }
                (Some(Item::Field(e)), Item::Field(f)) => match taken_over(e, f) {
                    Ok(f) => *e = f,
                    Err(why) => {
                        merging.rejected.get_or_insert(why);
                        *e = f.clone();
                    }
                },
                (Some(e), _) => *e = item.clone(),
                (None, Item::Block(b)) if list => {
                    let entry = Item::Block(self.entry_of(into, b, shared, merging));
                    // Compared as filled in, which is how a shared one was
                    // added before.
                    if !(shared && into.contains(&entry)) {
                        into.push(entry);
                    }
                }
                (None, _) => into.push(item.clone()),
            }
        }
    }

    /// Merges the block `b` over the inherited `e`, as a nested section
    /// takes the enclosing template's section of the same kind.
    fn merge_block(
        &self,
        e: &mut Block,
        b: &Block,
        shared: bool,
        declared: Option<&str>,
        merging: &mut Merging,
    ) {
        if retemplates(e, b) && !merging.active.contains(&pair(e, b)) {
            self.check_line(e, b, merging);
            merging.active.push(pair(e, b));
            let mut merged = match self.parent(e) {
                Some(_) => self.resolve_in(e, merging),
                None => e.clone(),
            };
            let child = self.resolve_in(b, merging);
            self.merge(&mut merged.items, &child.items, true, true, None, merging);
            merging.active.pop();
            // The inherited block's other attributes stay, under the
            // child's.
            merged.header.words = b.header.words.clone();
            merged.header.attrs = e.header.attrs.clone();
            set_attrs(&mut merged.header.attrs, &b.header.attrs);
            merged.header.attrs.retain(|(k, _)| !is_template_attr(k));
            merged.braced = b.braced;
            merged.line = b.line;
            merged.resolved_from = template(b).map(str::to_string);
            *e = merged;
            return;
        }
        // A pair already being merged, whose child's template is left to
        // resolve in turn, over what's merged in so far.
        let cycle = retemplates(e, b);
        // The template the inherited section brings, for which of the
        // child's sections are lists.
        let brought = built_from(e).or(declared).map(str::to_string);
        e.header.words = b.header.words.clone();
        set_attrs(&mut e.header.attrs, &b.header.attrs);
        if cycle {
            e.resolved_from = None;
        } else if e.resolved_from.is_some() {
            // Its template is merged in already, so mustn't be again.
            e.header.attrs.retain(|(k, _)| !is_template_attr(k));
        }
        e.braced = b.braced;
        e.line = b.line;
        self.merge(
            &mut e.items,
            &b.items,
            shared,
            false,
            brought.as_deref(),
            merging,
        );
    }

    /// A list's entry `b`, filled in from the list's section among `items`
    /// as a nested section is from the enclosing template's, if they have
    /// the section (`docs/spec/data.toml#list-sections`).
    fn entry_of(&self, items: &[Item], b: &Block, shared: bool, merging: &mut Merging) -> Block {
        let kind = b.kind().unwrap_or("");
        let section = items.iter().find_map(|i| match i {
            Item::Block(s) if s.slot().is_some_and(|k| k.eq_ignore_ascii_case(kind)) => Some(s),
            _ => None,
        });
        let Some(section) = section else {
            return b.clone();
        };
        let mut entry = section.clone();
        self.merge_block(&mut entry, b, shared, None, merging);
        entry
    }

    /// Notes in `merging` a `child` naming a template outside the line of the
    /// one `inherited` is built from, where both templates exist.
    fn check_line(&self, inherited: &Block, child: &Block, merging: &mut Merging) {
        let Some(named) = built_from(inherited) else {
            return;
        };
        let Some(own) = template(child) else {
            return;
        };
        if self.get(named).is_none()
            || self.get(own).is_none()
            || self.lineage(child).contains(&named.to_ascii_lowercase())
        {
            return;
        }
        merging.refused.get_or_insert_with(|| {
            format!(
                "[{}] at line {} names {own}, which isn't {named} or one of its descendants",
                child.kind().unwrap_or(""),
                child.line
            )
        });
    }

    /// Whether `item` is an entry of a list, which never takes the place of
    /// an inherited block, where the block it's written in holds the
    /// `inherited` items and is brought the template `brought`
    /// (`docs/spec/data.toml#list-entry-or-section`): where that block has a
    /// list section of its kind, or no section of its kind to fill in.
    fn is_list(&self, item: &Item, inherited: &[Item], brought: Option<&str>) -> bool {
        let Item::Block(b) = item else {
            return false;
        };
        let kind = b.kind().unwrap_or("");
        if !self.lists.contains(&kind.to_ascii_lowercase()) {
            return false;
        }
        let blocks = || {
            inherited.iter().filter_map(|i| match i {
                Item::Block(b) => Some(b),
                Item::Field(_) => None,
            })
        };
        if blocks().any(|s| declares_list(s, kind)) {
            return true;
        }
        let plain = |s: &Block| {
            s.slot().is_none() && s.kind().is_some_and(|k| k.eq_ignore_ascii_case(kind))
        };
        if !blocks().any(plain) {
            return true;
        }
        // Only now, as it's rare: whether the template the section brings
        // has the list.
        brought.and_then(|t| self.get(t)).is_some_and(|t| {
            let resolved = self.resolve(t);
            resolved.blocks().any(|s| declares_list(s, kind))
        })
    }
}

/// `child` as it takes the place of `inherited`, by the kinds of the two
/// values, or why the game rejects the file for it.
fn taken_over(inherited: &Field, child: &Field) -> Result<Field, String> {
    use ValueKind::*;
    // A typed line with no value still gives the field its kind.
    let (Some(was), Some(is)) = (inherited.declared(), child.kind()) else {
        return Ok(child.clone());
    };
    let refused = |why: &str| {
        Err(format!(
            "{} at line {} {why}, where its template's value is {}",
            child.key,
            child.line,
            was.describe()
        ))
    };
    let typed = child.ty.as_deref().and_then(ValueKind::of_type);
    if typed.is_some_and(|t| t != was) {
        return refused(&format!(
            "names the type {}",
            child.ty.as_deref().unwrap_or("")
        ));
    }
    let value = child.value.as_deref().unwrap_or("").trim();
    // Taken as quoted text, or as plain text as if its line were typed
    // `string`.
    let quoted = |value: &str| {
        Ok(Field {
            value: Some(value.to_string()),
            quoted: true,
            ..child.clone()
        })
    };
    let plain = || {
        Ok(Field {
            ty: Some("string".into()),
            ..child.clone()
        })
    };
    match (was, is) {
        (Fraction | Fixed, Text) => refused("is text"),
        (Bool, Text) => refused("is text"),
        (Bool, Whole) if value != "1" && value != "0" => refused("is a whole number but 1 or 0"),
        (Quoted, Text) if value.eq_ignore_ascii_case("null") => quoted(""),
        (Quoted, Text) => refused("is unquoted text"),
        (Quoted, Whole) => quoted(value),
        (Text, Whole | Fraction) => plain(),
        _ => Ok(child.clone()),
    }
}

/// Whether `item` takes the place of the inherited `existing`, unless it's a
/// list block (see [`Templates::is_list`]).
fn overrides(item: &Item, existing: &Item) -> bool {
    match (item, existing) {
        (Item::Field(f), Item::Field(e)) => f.key.eq_ignore_ascii_case(&e.key),
        (Item::Block(b), Item::Block(e)) => {
            // A slot's own kind is just `list` or `optional`, so that
            // alone can't pair them.
            let same_slot = match (b.slot(), e.slot()) {
                (Some(a), Some(b)) => a.eq_ignore_ascii_case(b),
                (a, b) => a.is_none() && b.is_none(),
            };
            same_slot
                && e.kind()
                    .unwrap_or("")
                    .eq_ignore_ascii_case(b.kind().unwrap_or(""))
        }
        _ => false,
    }
}

/// Whether the inherited `items` have a section `b` fills in, plain or
/// declared `optional`, but not a list.
fn has_section(items: &[Item], b: &Block) -> bool {
    let kind = b.kind().unwrap_or("");
    items.iter().any(|i| match i {
        Item::Block(s) => match s.slot() {
            Some(k) => k.eq_ignore_ascii_case(kind) && !declares_list(s, kind),
            None => same_section(s, b),
        },
        Item::Field(_) => false,
    })
}

/// Whether two plain sections have the same name, which ignores case.
fn same_section(a: &Block, b: &Block) -> bool {
    a.slot().is_none()
        && b.slot().is_none()
        && (a.kind().unwrap_or("")).eq_ignore_ascii_case(b.kind().unwrap_or(""))
}

/// A document's `[Template]` blocks, by lower-case name.
fn templates_of(root: &Block) -> impl Iterator<Item = (String, &Block)> {
    root.blocks_of("Template")
        .filter_map(|b| Some((b.name()?.to_ascii_lowercase(), b)))
}

/// The template of the section among `items` declaring `b`'s kind, as
/// `[optional MoverComponent Template=MoverComponent]` does.
fn slot_template<'b>(items: &'b [Item], b: &Block) -> Option<&'b str> {
    let kind = b.kind()?;
    items.iter().find_map(|i| match i {
        Item::Block(s) if s.slot().is_some_and(|k| k.eq_ignore_ascii_case(kind)) => template(s),
        _ => None,
    })
}

/// Whether `block` is a section declaring `kind` a list, as
/// `[list Effect]` or `[optional list Action]` do.
fn declares_list(block: &Block, kind: &str) -> bool {
    let words = &block.header.words;
    words
        .iter()
        .position(|w| w.eq_ignore_ascii_case("list"))
        .and_then(|i| words.get(i + 1))
        .is_some_and(|k| k.eq_ignore_ascii_case(kind))
}

/// Adds the lower-case kinds `block` declares as lists, at any depth. Not
/// just slots whose kind is `list`: an optional one can be a list too, as
/// in `[optional list Action]`.
fn find_lists(block: &Block, lists: &mut HashSet<String>) {
    let words = &block.header.words;
    if let Some(i) = words.iter().position(|w| w.eq_ignore_ascii_case("list"))
        && let Some(kind) = words.get(i + 1)
    {
        lists.insert(kind.to_ascii_lowercase());
    }
    for b in block.blocks() {
        find_lists(b, lists);
    }
}

/// Whether `child` names a template other than the one `inherited` does or
/// was built from.
fn retemplates(inherited: &Block, child: &Block) -> bool {
    match (built_from(inherited), template(child)) {
        (_, None) => false,
        (Some(a), Some(b)) => !a.eq_ignore_ascii_case(b),
        (None, Some(_)) => true,
    }
}

pub(crate) fn template(block: &Block) -> Option<&str> {
    block.attr("Template").or_else(|| block.attr("Inherit"))
}

/// The template a block names, or, once merging has dropped that name, the
/// one it was built from.
pub(crate) fn built_from(block: &Block) -> Option<&str> {
    template(block).or(block.resolved_from.as_deref())
}

/// The templates an inherited block was built from and the child block over
/// it names.
fn pair(inherited: &Block, child: &Block) -> (String, String) {
    let name = |t: Option<&str>| t.unwrap_or("").to_ascii_lowercase();
    (name(built_from(inherited)), name(template(child)))
}

/// Sets each of `over` in `attrs`, replacing one with the same key.
fn set_attrs(attrs: &mut Vec<(String, String)>, over: &[(String, String)]) {
    for (k, v) in over {
        match attrs.iter_mut().find(|(ek, _)| ek.eq_ignore_ascii_case(k)) {
            Some(attr) => *attr = (k.clone(), v.clone()),
            None => attrs.push((k.clone(), v.clone())),
        }
    }
}

fn is_template_attr(key: &str) -> bool {
    key.eq_ignore_ascii_case("Template") || key.eq_ignore_ascii_case("Inherit")
}
