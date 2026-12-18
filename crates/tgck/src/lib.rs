//! Readers for "TGCK" files, as used by Axis & Allies (2004).
//!
//! One container format ([`container`]) holds named, optionally zlib-compressed
//! sections. The game uses it for:
//! - `.rwd` file archives ([`archive`])
//! - `.rmp` maps ([`map`])

use std::fmt;
use std::io;
use std::ops::RangeInclusive;

pub mod archive;
pub mod container;
pub mod diff;
pub mod map;

pub use archive::{Archive, Entry};
pub use container::{Container, Section};
pub use map::Map;

#[derive(Debug)]
pub enum Error {
    Io(io::Error),
    BadMagic([u8; 4]),
    UnsupportedVersion(u32),
    MissingSection(&'static str),
    Corrupt(String),
    /// Data that can't be written in the format it asks for.
    Unwritable(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Io(e) => write!(f, "I/O error: {e}"),
            Error::BadMagic(m) => write!(f, "not a TGCK file (magic {m:02x?})"),
            Error::UnsupportedVersion(v) => write!(f, "unsupported TGCK version {v}"),
            Error::MissingSection(s) => write!(f, "file has no {s:?} section"),
            Error::Corrupt(s) => write!(f, "corrupt file: {s}"),
            Error::Unwritable(s) => write!(f, "can't write: {s}"),
        }
    }
}

impl std::error::Error for Error {}

impl From<io::Error> for Error {
    fn from(e: io::Error) -> Self {
        Error::Io(e)
    }
}

pub type Result<T> = std::result::Result<T, Error>;

/// Bounds-checked little-endian reader over a section payload.
#[derive(Clone)]
pub(crate) struct Cursor<'a> {
    buf: &'a [u8],
    pos: usize,
    pub(crate) ctx: Context,
}

/// What data's layout depends on beyond its own bytes, for the readers
/// under the one that sets it.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Context {
    /// Whether this is a saved game's, which keeps the text of what it
    /// shows the player beside each string id (see [`Cursor::shown`]).
    pub(crate) saved: bool,
    /// The world version, for data whose layout follows it; see
    /// [`Cursor::world_version`].
    pub(crate) world_version: Option<u32>,
}

impl Context {
    /// A saved game's if `saved`, with no world version.
    #[cfg(test)]
    pub(crate) fn saved(saved: bool) -> Self {
        Context {
            saved,
            world_version: None,
        }
    }
    /// A saved game's if `saved`, in a world of `world_version`.
    pub(crate) fn world(world_version: u32, saved: bool) -> Self {
        Context {
            saved,
            world_version: Some(world_version),
        }
    }
    /// The world version the data is read or written in.
    ///
    /// # Panics
    /// If it wasn't given one, which is a bug in the reader or writer that
    /// made the context, not bad data.
    pub(crate) fn world_version(&self) -> u32 {
        self.world_version
            .expect("data in a world-versioned layout has a world version")
    }
}

impl<'a> Cursor<'a> {
    pub(crate) fn new(buf: &'a [u8]) -> Self {
        Cursor::new_in(buf, Context::default())
    }
    /// A cursor over a map's `buf` in a world of `world_version`.
    #[cfg(test)]
    pub(crate) fn in_world(buf: &'a [u8], world_version: u32) -> Self {
        Cursor::new_in(buf, Context::world(world_version, false))
    }
    /// A cursor over `buf` that reads it in `ctx`.
    pub(crate) fn new_in(buf: &'a [u8], ctx: Context) -> Self {
        Cursor { buf, pos: 0, ctx }
    }
    /// [`Cursor::whole`] in `ctx`.
    pub(crate) fn whole_in<T>(
        data: &'a [u8],
        what: &str,
        ctx: Context,
        read: impl FnOnce(&mut Cursor<'a>) -> Result<T>,
    ) -> Result<T> {
        let mut cur = Cursor::new_in(data, ctx);
        let value = read(&mut cur)?;
        cur.finish(what)?;
        Ok(value)
    }
    /// The world version the data was read in; see
    /// [`Context::world_version`].
    pub(crate) fn world_version(&self) -> u32 {
        self.ctx.world_version()
    }
    /// The text a saved game keeps after a string id the player is shown,
    /// `id`; None in a map, or for an empty id.
    pub(crate) fn shown(&mut self, id: &str) -> Result<Option<String>> {
        self.optional(self.ctx.saved && !id.is_empty(), Cursor::string)
    }
    /// Reads the whole of `data` with `read`, refusing bytes it leaves;
    /// `what` names the data if it does.
    pub(crate) fn whole<T>(
        data: &'a [u8],
        what: &str,
        read: impl FnOnce(&mut Cursor<'a>) -> Result<T>,
    ) -> Result<T> {
        Cursor::whole_in(data, what, Context::default(), read)
    }
    pub(crate) fn bytes(&mut self, n: usize) -> Result<&'a [u8]> {
        let end = self.pos.checked_add(n).filter(|&e| e <= self.buf.len());
        let end =
            end.ok_or_else(|| Error::Corrupt(format!("truncated at byte {} (+{n})", self.pos)))?;
        let s = &self.buf[self.pos..end];
        self.pos = end;
        Ok(s)
    }
    pub(crate) fn u8(&mut self) -> Result<u8> {
        Ok(self.bytes(1)?[0])
    }
    pub(crate) fn u16(&mut self) -> Result<u16> {
        Ok(u16::from_le_bytes(self.bytes(2)?.try_into().unwrap()))
    }
    pub(crate) fn u32(&mut self) -> Result<u32> {
        Ok(u32::from_le_bytes(self.bytes(4)?.try_into().unwrap()))
    }
    pub(crate) fn u64(&mut self) -> Result<u64> {
        Ok(u64::from_le_bytes(self.bytes(8)?.try_into().unwrap()))
    }
    pub(crate) fn i32(&mut self) -> Result<i32> {
        Ok(i32::from_le_bytes(self.bytes(4)?.try_into().unwrap()))
    }
    pub(crate) fn f32(&mut self) -> Result<f32> {
        Ok(f32::from_le_bytes(self.bytes(4)?.try_into().unwrap()))
    }
    pub(crate) fn f32s<const N: usize>(&mut self) -> Result<[f32; N]> {
        let mut out = [0.0; N];
        for v in &mut out {
            *v = self.f32()?;
        }
        Ok(out)
    }
    /// `u16` length in code units, then UTF-16LE. Decoded strictly, NULs
    /// and all, so that a string saves back as it was read.
    pub(crate) fn string(&mut self) -> Result<String> {
        let at = self.pos();
        let len = self.u16()? as usize;
        char::decode_utf16(utf16_units(self.bytes(len * 2)?))
            .collect::<std::result::Result<String, _>>()
            .map_err(|_| Error::Corrupt(format!("string at byte {at} isn't valid UTF-16")))
    }
    /// A `u32` count, then that many items; what's reserved up front is
    /// capped by the bytes left so a corrupt count can't reserve too much.
    pub(crate) fn list<T>(
        &mut self,
        mut item: impl FnMut(&mut Cursor<'a>) -> Result<T>,
    ) -> Result<Vec<T>> {
        let n = self.u32()? as usize;
        let mut items = Vec::with_capacity(n.min(self.remaining() / size_of::<T>().max(1)));
        for _ in 0..n {
            items.push(item(self)?);
        }
        Ok(items)
    }
    /// A `u32` count, then that many slots, each a presence flag and, if
    /// set, an item read knowing its slot's index.
    pub(crate) fn slots<T>(
        &mut self,
        what: &str,
        mut item: impl FnMut(&mut Cursor<'a>, u32) -> Result<T>,
    ) -> Result<Vec<Option<T>>> {
        let n = self.u32()?;
        (0..n)
            .map(|index| self.flagged(what, |cur| item(cur, index)))
            .collect()
    }
    /// A presence flag, then the value if it's set.
    pub(crate) fn flagged<T>(
        &mut self,
        what: &str,
        read: impl FnOnce(&mut Cursor<'a>) -> Result<T>,
    ) -> Result<Option<T>> {
        let present = self.bool(what)?;
        self.optional(present, read)
    }
    pub(crate) fn u32s(&mut self) -> Result<Vec<u32>> {
        self.list(Cursor::u32)
    }
    pub(crate) fn strings(&mut self) -> Result<Vec<String>> {
        self.list(Cursor::string)
    }
    /// A list of `(string, value)` pairs.
    pub(crate) fn pairs<T>(
        &mut self,
        mut value: impl FnMut(&mut Cursor<'a>) -> Result<T>,
    ) -> Result<Vec<(String, T)>> {
        self.list(|cur| Ok((cur.string()?, value(cur)?)))
    }
    /// A byte that must be 0 or 1.
    pub(crate) fn bool(&mut self, what: &str) -> Result<bool> {
        match self.u8()? {
            0 => Ok(false),
            1 => Ok(true),
            b => Err(Error::Corrupt(format!("{what} is {b}"))),
        }
    }
    /// Reads a value with `read` if `has`, as the version or a presence flag
    /// decides; the inverse of [`Writer::optional`].
    pub(crate) fn optional<T>(
        &mut self,
        has: bool,
        read: impl FnOnce(&mut Cursor<'a>) -> Result<T>,
    ) -> Result<Option<T>> {
        has.then(|| read(self)).transpose()
    }
    /// A `u32` version, checked with [`check_version`].
    pub(crate) fn version(&mut self, what: &str, versions: RangeInclusive<u32>) -> Result<u32> {
        check_version(what, self.u32()?, versions)
    }
    /// A `u32` that has only one valid value, so that writing that value
    /// back reproduces the file.
    pub(crate) fn expect(&mut self, what: &str, want: u32) -> Result<()> {
        match self.u32()? {
            v if v == want => Ok(()),
            v => Err(Error::Corrupt(format!("{what} is {v}, expected {want}"))),
        }
    }
    pub(crate) fn pos(&self) -> usize {
        self.pos
    }
    pub(crate) fn seek(&mut self, pos: usize) {
        self.pos = pos.min(self.buf.len());
    }
    pub(crate) fn remaining(&self) -> usize {
        self.buf.len() - self.pos
    }
    pub(crate) fn at_end(&self) -> bool {
        self.pos == self.buf.len()
    }
    /// What was read since `from`.
    pub(crate) fn since(&self, from: usize) -> &'a [u8] {
        &self.buf[from..self.pos]
    }
    pub(crate) fn rest(&mut self) -> &'a [u8] {
        let s = &self.buf[self.pos..];
        self.pos = self.buf.len();
        s
    }
    pub(crate) fn finish(&self, what: &str) -> Result<()> {
        match self.buf.len() - self.pos {
            0 => Ok(()),
            n => Err(Error::Corrupt(format!("{what} has {n} trailing bytes"))),
        }
    }
}

/// The inverse of [`Cursor`].
#[derive(Default)]
pub(crate) struct Writer {
    pub(crate) buf: Vec<u8>,
    /// What the data will be read in, as [`Cursor::ctx`].
    pub(crate) ctx: Context,
}

impl Writer {
    /// A writer of data that will be read in `ctx`.
    pub(crate) fn new_in(ctx: Context) -> Self {
        Writer {
            buf: Vec::new(),
            ctx,
        }
    }
    /// A writer of a map's data in a world of `world_version`.
    #[cfg(test)]
    pub(crate) fn in_world(world_version: u32) -> Self {
        Writer::new_in(Context::world(world_version, false))
    }
    /// The world version the data will be read in; see
    /// [`Context::world_version`].
    pub(crate) fn world_version(&self) -> u32 {
        self.ctx.world_version()
    }
    /// The inverse of [`Cursor::shown`]: `text` after the id `id`, which
    /// is never followed by text when it's empty.
    pub(crate) fn shown(&mut self, id: &str, text: Option<&str>) -> Result<()> {
        match text {
            Some(_) if id.is_empty() => {
                Err(Error::Unwritable("text after an empty string id".into()))
            }
            Some(text) => self.string(text),
            None => Ok(()),
        }
    }
    pub(crate) fn bytes(&mut self, b: &[u8]) {
        self.buf.extend_from_slice(b);
    }
    pub(crate) fn u8(&mut self, v: u8) {
        self.buf.push(v);
    }
    /// The inverse of [`Cursor::bool`].
    pub(crate) fn bool(&mut self, v: bool) {
        self.u8(v.into());
    }
    pub(crate) fn u16(&mut self, v: u16) {
        self.bytes(&v.to_le_bytes());
    }
    pub(crate) fn u32(&mut self, v: u32) {
        self.bytes(&v.to_le_bytes());
    }
    pub(crate) fn u64(&mut self, v: u64) {
        self.bytes(&v.to_le_bytes());
    }
    pub(crate) fn i32(&mut self, v: i32) {
        self.bytes(&v.to_le_bytes());
    }
    pub(crate) fn f32(&mut self, v: f32) {
        self.bytes(&v.to_le_bytes());
    }
    pub(crate) fn f32s(&mut self, vs: &[f32]) {
        vs.iter().for_each(|&v| self.f32(v));
    }
    pub(crate) fn string(&mut self, s: &str) -> Result<()> {
        let n = s.encode_utf16().count();
        let len = u16::try_from(n)
            .map_err(|_| Error::Unwritable(format!("{n} UTF-16 units in a string")))?;
        self.buf.reserve(2 + 2 * n);
        self.u16(len);
        s.encode_utf16().for_each(|u| self.u16(u));
        Ok(())
    }
    /// A list's `u32` count; `what` names the list if it's too long.
    pub(crate) fn count(&mut self, what: &str, n: usize) -> Result<()> {
        let n = u32::try_from(n).map_err(|_| Error::Unwritable(format!("{n} {what}")))?;
        self.u32(n);
        Ok(())
    }
    /// The inverse of [`Cursor::list`].
    pub(crate) fn list<T>(
        &mut self,
        what: &str,
        items: &[T],
        mut item: impl FnMut(&mut Writer, &T) -> Result<()>,
    ) -> Result<()> {
        self.count(what, items.len())?;
        items.iter().try_for_each(|i| item(self, i))
    }
    /// The inverse of [`Cursor::slots`].
    pub(crate) fn slots<T>(
        &mut self,
        what: &str,
        slots: &[Option<T>],
        mut item: impl FnMut(&mut Writer, &T, u32) -> Result<()>,
    ) -> Result<()> {
        self.count(what, slots.len())?;
        for (index, slot) in (0..).zip(slots) {
            self.flagged(slot.as_ref(), |w, slot| item(w, slot, index))?;
        }
        Ok(())
    }
    /// The inverse of [`Cursor::flagged`].
    pub(crate) fn flagged<T, W: Written>(
        &mut self,
        value: Option<T>,
        write: impl FnOnce(&mut Writer, T) -> W,
    ) -> Result<()> {
        self.bool(value.is_some());
        value.map_or(Ok(()), |v| write(self, v).written())
    }
    /// The inverse of [`Cursor::u32s`].
    pub(crate) fn u32s(&mut self, what: &str, vs: &[u32]) -> Result<()> {
        self.count(what, vs.len())?;
        vs.iter().for_each(|&v| self.u32(v));
        Ok(())
    }
    /// The inverse of `Cursor::list(Cursor::f32)`.
    pub(crate) fn f32_list(&mut self, what: &str, vs: &[f32]) -> Result<()> {
        self.count(what, vs.len())?;
        self.f32s(vs);
        Ok(())
    }
    /// The inverse of [`Cursor::strings`].
    pub(crate) fn strings(&mut self, what: &str, vs: &[String]) -> Result<()> {
        self.list(what, vs, |w, s| w.string(s))
    }
    /// The inverse of [`Cursor::pairs`].
    pub(crate) fn pairs<T: Copy>(
        &mut self,
        what: &str,
        pairs: &[(String, T)],
        mut value: impl FnMut(&mut Writer, T),
    ) -> Result<()> {
        self.list(what, pairs, |w, (s, v)| {
            w.string(s)?;
            value(w, *v);
            Ok(())
        })
    }
    /// Writes `value` with `write` if the record has it (as its version or a
    /// flag decides), checking that it's set exactly when it does.
    pub(crate) fn optional<T, W: Written>(
        &mut self,
        has: bool,
        what: &str,
        value: Option<T>,
        write: impl FnOnce(&mut Writer, T) -> W,
    ) -> Result<()> {
        match (has, value) {
            (true, Some(v)) => write(self, v).written(),
            (false, None) => Ok(()),
            _ => Err(Error::Unwritable(format!(
                "{what} must be set exactly when its record has it"
            ))),
        }
    }
}

/// What a write returns, so that [`Writer::optional`] takes writes that
/// can fail and those that can't alike.
pub(crate) trait Written {
    fn written(self) -> Result<()>;
}

impl Written for () {
    fn written(self) -> Result<()> {
        Ok(())
    }
}

impl Written for Result<()> {
    fn written(self) -> Result<()> {
        self
    }
}

/// A value read and written alike: a field of a [`record!`], or a record
/// itself.
pub(crate) trait Field: Sized {
    fn parse(cur: &mut Cursor) -> Result<Self>;
    fn write(&self, w: &mut Writer) -> Result<()>;
}

macro_rules! plain_fields {
    ($($ty:ty: $read:expr, $write:expr;)*) => {$(
        impl Field for $ty {
            fn parse(cur: &mut Cursor) -> Result<Self> {
                $read(cur)
            }
            fn write(&self, w: &mut Writer) -> Result<()> {
                $write(w, *self);
                Ok(())
            }
        }
    )*};
}

plain_fields! {
    u8: Cursor::u8, Writer::u8;
    u32: Cursor::u32, Writer::u32;
    i32: Cursor::i32, Writer::i32;
    f32: Cursor::f32, Writer::f32;
    bool: |cur: &mut Cursor| cur.bool("flag"), Writer::bool;
}

impl Field for String {
    fn parse(cur: &mut Cursor) -> Result<Self> {
        cur.string()
    }
    fn write(&self, w: &mut Writer) -> Result<()> {
        w.string(self)
    }
}

/// A [`Cursor::list`].
impl<T: Field> Field for Vec<T> {
    fn parse(cur: &mut Cursor) -> Result<Self> {
        cur.list(T::parse)
    }
    fn write(&self, w: &mut Writer) -> Result<()> {
        w.list("items", self, |w, v| v.write(w))
    }
}

impl<T: Field, const N: usize> Field for [T; N] {
    fn parse(cur: &mut Cursor) -> Result<Self> {
        let items: Vec<T> = (0..N).map(|_| T::parse(cur)).collect::<Result<_>>()?;
        Ok(items
            .try_into()
            .unwrap_or_else(|_| unreachable!("{N} items")))
    }
    fn write(&self, w: &mut Writer) -> Result<()> {
        self.iter().try_for_each(|v| v.write(w))
    }
}

/// A [`Cursor::flagged`].
impl<T: Field> Field for Option<T> {
    fn parse(cur: &mut Cursor) -> Result<Self> {
        cur.flagged("presence flag", T::parse)
    }
    fn write(&self, w: &mut Writer) -> Result<()> {
        w.flagged(self.as_ref(), |w, v| v.write(w))
    }
}

impl<A: Field, B: Field> Field for (A, B) {
    fn parse(cur: &mut Cursor) -> Result<Self> {
        Ok((A::parse(cur)?, B::parse(cur)?))
    }
    fn write(&self, w: &mut Writer) -> Result<()> {
        self.0.write(w)?;
        self.1.write(w)
    }
}

/// Calls `read`, typing its closure for [`record!`].
pub(crate) fn read_with<'a, T>(
    cur: &mut Cursor<'a>,
    read: impl FnOnce(&mut Cursor<'a>) -> Result<T>,
) -> Result<T> {
    read(cur)
}

/// Calls `write`, typing its closure for [`record!`].
pub(crate) fn write_with<T, W: Written>(
    w: &mut Writer,
    value: T,
    write: impl FnOnce(&mut Writer, T) -> W,
) -> Result<()> {
    write(w, value).written()
}

/// Declares a struct whose fields are read in order and written back the
/// same way, so that each field's layout and the version that has it are
/// written once.
///
/// Each field is a [`Field`], or names how it's read and written as
/// `= (read, write)`: `read` takes the cursor, `write` the writer and the
/// field, and either may use the fields before it. A field with
/// `where $cond` is there only when `$cond` on the version holds, and is an
/// `Option`.
///
/// The record's version comes in one of three ways:
/// - `Name { .. }` has none, and is a [`Field`].
/// - `Name(v) { .. }` is given it by what holds it, as `v`, to its
///   inherent `parse`, `write` and `empty`.
/// - `Name(v) { .., @version("name", 0..=3), .. }` reads its own `u32`
///   version, checked with [`Cursor::version`], into a `version` field
///   where the marker is, and is a [`Field`]. The fields before the marker
///   don't depend on the version.
///
/// The versioned ones have `empty(v)`: one of version `v` with each field
/// it has at its type's default.
macro_rules! record {
    (
        $(#[$meta:meta])*
        $name:ident($v:ident) {
            $($(#[$pmeta:meta])* $pfield:ident: $pty:ty,)*
            @version($what:literal, $versions:expr),
            $($(#[$fmeta:meta])* $field:ident: $ty:ty
                $(= ($read:expr, $write:expr $(,)?))? $(where $cond:expr)?,)*
        }
    ) => {
        $(#[$meta])*
        #[derive(Debug, Clone, PartialEq)]
        pub struct $name {
            $($(#[$pmeta])* pub $pfield: $pty,)*
            pub version: u32,
            $($(#[$fmeta])* pub $field: $crate::record!(@type $ty, [$($cond)?]),)*
        }

        impl $name {
            /// One of version `v` with every field it has at its type's
            /// default.
            #[allow(dead_code)]
            pub fn empty($v: u32) -> Self {
                $name {
                    $($pfield: <$pty>::default(),)*
                    version: $v,
                    $($field: $crate::record!(@empty $ty, [$($cond)?]),)*
                }
            }
        }

        impl $crate::Field for $name {
            fn parse(cur: &mut $crate::Cursor) -> $crate::Result<Self> {
                $(let $pfield = <$pty as $crate::Field>::parse(cur)?;)*
                let $v = cur.version($what, $versions)?;
                $(let $field = $crate::record!(
                    @read cur, $ty, [$($read, $write)?], [$($cond)?]
                );)*
                Ok($name { $($pfield,)* version: $v, $($field,)* })
            }

            fn write(&self, w: &mut $crate::Writer) -> $crate::Result<()> {
                let $name { $($pfield,)* version, $($field,)* } = self;
                $($crate::Field::write($pfield, w)?;)*
                let $v = *version;
                w.u32($v);
                $($crate::record!(
                    @write w, $name, $field, [$($read, $write)?], [$($cond)?]
                );)*
                Ok(())
            }
        }
    };
    (
        $(#[$meta:meta])*
        $name:ident($v:ident) {
            $($(#[$fmeta:meta])* $field:ident: $ty:ty
                $(= ($read:expr, $write:expr $(,)?))? $(where $cond:expr)?,)*
        }
    ) => {
        $(#[$meta])*
        #[derive(Debug, Clone, PartialEq)]
        pub struct $name {
            $($(#[$fmeta])* pub $field: $crate::record!(@type $ty, [$($cond)?]),)*
        }

        impl $name {
            fn parse(cur: &mut $crate::Cursor, $v: u32) -> $crate::Result<Self> {
                $(let $field = $crate::record!(
                    @read cur, $ty, [$($read, $write)?], [$($cond)?]
                );)*
                Ok($name { $($field,)* })
            }

            /// One of version `v` with every field it has at its type's
            /// default.
            #[allow(dead_code)]
            pub fn empty($v: u32) -> Self {
                $name { $($field: $crate::record!(@empty $ty, [$($cond)?]),)* }
            }

            fn write(&self, w: &mut $crate::Writer, $v: u32) -> $crate::Result<()> {
                let $name { $($field,)* } = self;
                $($crate::record!(
                    @write w, $name, $field, [$($read, $write)?], [$($cond)?]
                );)*
                Ok(())
            }
        }
    };
    (
        $(#[$meta:meta])*
        $name:ident {
            $($(#[$fmeta:meta])* $field:ident: $ty:ty
                $(= ($read:expr, $write:expr $(,)?))?,)*
        }
    ) => {
        $(#[$meta])*
        #[derive(Debug, Clone, PartialEq)]
        pub struct $name {
            $($(#[$fmeta])* pub $field: $ty,)*
        }

        impl $crate::Field for $name {
            fn parse(cur: &mut $crate::Cursor) -> $crate::Result<Self> {
                $(let $field = $crate::record!(@read cur, $ty, [$($read, $write)?], []);)*
                Ok($name { $($field,)* })
            }

            fn write(&self, w: &mut $crate::Writer) -> $crate::Result<()> {
                let $name { $($field,)* } = self;
                $($crate::record!(@write w, $name, $field, [$($read, $write)?], []);)*
                Ok(())
            }
        }
    };
    (@type $ty:ty, []) => { $ty };
    (@type $ty:ty, [$cond:expr]) => { Option<$ty> };
    (@empty $ty:ty, []) => { <$ty>::default() };
    (@empty $ty:ty, [$cond:expr]) => { ($cond).then(<$ty>::default) };
    (@read $cur:ident, $ty:ty, [], []) => { <$ty as $crate::Field>::parse($cur)? };
    (@read $cur:ident, $ty:ty, [], [$cond:expr]) => {
        $cur.optional($cond, <$ty as $crate::Field>::parse)?
    };
    (@read $cur:ident, $ty:ty, [$read:expr, $write:expr], []) => {
        $crate::read_with($cur, $read)?
    };
    (@read $cur:ident, $ty:ty, [$read:expr, $write:expr], [$cond:expr]) => {
        $cur.optional($cond, $read)?
    };
    (@write $w:ident, $name:ident, $field:ident, [], []) => {
        $crate::Field::write($field, $w)?
    };
    (@write $w:ident, $name:ident, $field:ident, [], [$cond:expr]) => {
        $w.optional($cond, $crate::record!(@what $name, $field), $field.as_ref(), |w, f| {
            $crate::Field::write(f, w)
        })?
    };
    (@write $w:ident, $name:ident, $field:ident, [$read:expr, $write:expr], []) => {
        $crate::write_with($w, $field, $write)?
    };
    (@write $w:ident, $name:ident, $field:ident, [$read:expr, $write:expr], [$cond:expr]) => {
        $w.optional($cond, $crate::record!(@what $name, $field), $field.as_ref(), $write)?
    };
    (@what $name:ident, $field:ident) => { concat!(stringify!($name), "'s ", stringify!($field)) };
}

pub(crate) use record;

/// `version`, if it's one of `versions`.
pub(crate) fn check_version(
    what: &str,
    version: u32,
    versions: RangeInclusive<u32>,
) -> Result<u32> {
    if versions.contains(&version) {
        Ok(version)
    } else {
        Err(Error::Corrupt(format!("{what} version {version}")))
    }
}

/// Decodes UTF-16LE up to the first NUL, replacing invalid units, as for a
/// fixed-size padded name like a section's.
pub(crate) fn utf16_lossy(bytes: &[u8]) -> String {
    let units: Vec<u16> = utf16_units(bytes).take_while(|&u| u != 0).collect();
    String::from_utf16_lossy(&units)
}

/// UTF-16LE code units, ignoring an odd last byte.
fn utf16_units(bytes: &[u8]) -> impl Iterator<Item = u16> + '_ {
    bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|&c| u16::from_le_bytes(c))
}

#[cfg(test)]
pub(crate) mod tests {
    pub fn utf16(s: &str) -> Vec<u8> {
        s.encode_utf16().flat_map(u16::to_le_bytes).collect()
    }

    /// A string as [`crate::Cursor::string`] reads it.
    pub fn string(s: &str) -> Vec<u8> {
        let mut b = (s.encode_utf16().count() as u16).to_le_bytes().to_vec();
        b.extend(utf16(s));
        b
    }

    /// Builds a container from `(name, payload, compress)` triples.
    pub fn build_container(sections: &[(&str, &[u8], bool)]) -> Vec<u8> {
        let mut out = crate::container::MAGIC.to_vec();
        out.extend(crate::container::VERSION.to_le_bytes());
        out.extend((sections.len() as u32).to_le_bytes());
        let mut table = Vec::new();
        for (name, payload, compress) in sections {
            let stored = if *compress {
                miniz_oxide::deflate::compress_to_vec_zlib(payload, crate::container::ZLIB_LEVEL)
            } else {
                payload.to_vec()
            };
            let mut rec = utf16(name);
            rec.resize(crate::container::SECTION_NAME_LEN, 0);
            rec.extend((out.len() as u64).to_le_bytes());
            rec.extend((stored.len() as u64).to_le_bytes());
            rec.extend((*compress as u64).to_le_bytes());
            rec.extend((payload.len() as u64).to_le_bytes());
            table.extend(rec);
            out.extend(stored);
        }
        out.extend(table);
        out
    }

    #[test]
    fn reads_strings_as_they_will_be_written() {
        let s = "a\0b\u{e9}";
        let bytes = string(s);
        assert_eq!(crate::Cursor::new(&bytes).string().unwrap(), s);
        let mut w = crate::Writer::default();
        w.string(s).unwrap();
        assert_eq!(w.buf, bytes);

        // An unpaired surrogate can't be held in a `String`.
        let bad = [1, 0, 0x00, 0xd8];
        assert!(crate::Cursor::new(&bad).string().is_err());
    }
}
