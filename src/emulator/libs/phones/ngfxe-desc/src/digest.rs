// SPDX-License-Identifier: MPL-2.0

//! The machine digest's encoding (`docs/formats/hash-folds.md#the-machine-digest`): a board's machine-reaching values,
//! written canonically under keys the encoding names, so the digest covers the values, never the Rust that holds them.
//!
//! A board's digest (`ngfxe_catalogue::machine_digest`, FNV-1a-64 over these bytes) is pinned per board and, outside
//! the reference set, folded into its configuration id, its snapshots' identity and its dies' cache key. So the
//! encoding moves only when a value does:
//!
//! - **Values under stable keys.** A descriptor type writes its fields under keys its impl spells as literals
//!   (`"asic-id"`), and an enum its value under a key the type declares (`"lead3"`, not `DspKind::Lead3`), so a renamed
//!   type, field or variant writes the same bytes. A key is never reused for another meaning.
//! - **Nothing for what is absent.** `None`, an empty slice, a [`Fact::Unknown`] (never its reason), and a record or
//!   list whose entries are all absent write no byte, not even their key. [`Fact::Candidates`] writes the chosen value
//!   only.
//! - **Nothing that documents a value**: no title, reference designator, parts-list wording, evidence tag or citation.
//!   A corrected title or an upgraded tag moves nothing.
//! - **A format first.** The bytes begin with [`FORMAT`] (`md1`), so a change to the encoding itself is named.
//!
//! **The growth rule**: a descriptor struct that reaches the digest grows only by variants or optional fields (an
//! `Option`, a slice, a `Fact`); an absent new field moves no board. A reshape keeps its keys: a field moved into a new
//! body keeps its old key, a split enum writes its old values' keys. Every impl destructures its type **exhaustively**
//! (no `..`), so a new field fails to compile until its impl writes or skips it; `cargo xtask check-facts` refuses a
//! `..` in a digest impl and a skipped field that is not a label or evidence.
//!
//! The impls sit beside their types: a struct as a table of `field => "key"` then `skip { … }` (`digest_fields!`), a
//! fieldless enum as its keys (`digest_keys!`), the rest written out. The leaves (integers, flags, text, options,
//! slices, arrays, references, facts) are here.

use core::cell::Cell;

use crate::fact::{Fact, FactValue};

/// The format: the first bytes of every encoding. A change to what the bytes mean is a new format (`md2`), whose
/// commit names the rows it re-pins.
pub const FORMAT: &[u8; 3] = b"md1";

/// A record begins: `0x01`, its key. Written only when something inside it is.
const OPEN: u8 = 0x01;
/// The record that began last ends.
const CLOSE: u8 = 0x02;
/// An enum's value: `0x03`, the key its type declares for it.
const VARIANT: u8 = 0x03;
/// An unsigned integer: `0x04`, its key, the value as eight bytes, least significant first (whatever its width).
const UINT: u8 = 0x04;
/// A flag: `0x05`, its key, `0x00` or `0x01`.
const FLAG: u8 = 0x05;
/// Text: `0x06`, its key, its length as four bytes least significant first, its UTF-8 bytes.
const TEXT: u8 = 0x06;

/// Where an encoding goes: a hasher (the catalogue's FNV-1a-64), or a buffer in a test.
pub trait Sink {
    /// Takes the next bytes of the encoding.
    fn write(&mut self, bytes: &[u8]);
}

/// The key of a record's entry: a name its type's impl spells, or a list position.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Key {
    /// A name: one to 255 bytes, written as its length (one byte) and its bytes.
    Name(&'static str),
    /// A list's element: `0x00` (no name is empty), the position as four bytes least significant first.
    At(u32),
}

impl From<&'static str> for Key {
    fn from(name: &'static str) -> Self {
        Key::Name(name)
    }
}

/// A value written under a key in the enclosing record: a leaf (integer, flag, text), a fact, an option, a list, or a
/// record ([`DigestRecord`], framed by `digest_record!`).
pub trait MachineDigest {
    /// Writes the value under `key`; an absent value writes nothing.
    fn digest(&self, key: Key, w: &mut DigestWriter<'_>);
}

/// A descriptor written as a record's entries: a struct's fields, or an enum's value key then that value's fields.
/// Under a key it is framed ([`MachineDigest`]); a parent may instead write a payload's entries inline (a
/// [`Node`](crate::node::Node) writes `"soc"`, then its silicon's entries), so wrapping or unwrapping a struct keeps
/// its bytes.
pub trait DigestRecord {
    /// Writes the entries into the record `w` has open.
    fn entries(&self, w: &mut DigestWriter<'_>);
}

/// A record begun around the writer: its key, whether its `OPEN` is written, and the enclosing record.
struct Frame<'f> {
    key: Key,
    open: Cell<bool>,
    up: Option<&'f Frame<'f>>,
}

/// The writer the impls write into. It frames records lazily, so an empty record writes nothing.
pub struct DigestWriter<'w> {
    sink: &'w mut dyn Sink,
    frame: Option<&'w Frame<'w>>,
}

impl DigestWriter<'_> {
    /// Writes `value` under the name `key` (sugar for [`MachineDigest::digest`]).
    pub fn field<T: MachineDigest + ?Sized>(&mut self, key: &'static str, value: &T) {
        value.digest(Key::Name(key), self);
    }

    /// Writes what `body` writes as a record under `key`; nothing when `body` writes nothing.
    pub fn record(&mut self, key: Key, body: impl FnOnce(&mut DigestWriter<'_>)) {
        let frame = Frame {
            key,
            open: Cell::new(false),
            up: self.frame,
        };
        body(&mut DigestWriter {
            sink: &mut *self.sink,
            frame: Some(&frame),
        });
        if frame.open.get() {
            self.sink.write(&[CLOSE]);
        }
    }

    /// Writes an enum's value key, always (a value is never absent); the variant's fields follow in the same record.
    pub fn variant(&mut self, key: &'static str) {
        self.item(VARIANT, Key::Name(key));
    }

    /// Writes an unsigned integer under `key`.
    pub fn uint(&mut self, key: Key, value: u64) {
        self.item(UINT, key);
        self.sink.write(&value.to_le_bytes());
    }

    /// Writes a flag under `key`.
    pub fn flag(&mut self, key: Key, value: bool) {
        self.item(FLAG, key);
        self.sink.write(&[u8::from(value)]);
    }

    /// Writes text under `key`.
    pub fn text(&mut self, key: Key, value: &str) {
        self.item(TEXT, key);
        let len = u32::try_from(value.len()).unwrap_or(u32::MAX);
        self.sink.write(&len.to_le_bytes());
        self.sink.write(value.as_bytes());
    }

    /// Writes an item's tag and key, after opening the enclosing records not yet open.
    fn item(&mut self, tag: u8, key: Key) {
        open(self.sink, self.frame);
        self.sink.write(&[tag]);
        write_key(self.sink, key);
    }
}

/// Writes the `OPEN` of `frame` and of every record around it not yet written, outermost first.
fn open(sink: &mut dyn Sink, frame: Option<&Frame<'_>>) {
    if let Some(f) = frame
        && !f.open.get()
    {
        open(sink, f.up);
        sink.write(&[OPEN]);
        write_key(sink, f.key);
        f.open.set(true);
    }
}

fn write_key(sink: &mut dyn Sink, key: Key) {
    match key {
        Key::Name(name) => {
            debug_assert!(
                (1..=255).contains(&name.len()),
                "a digest key is one to 255 bytes: {name:?}"
            );
            let len = u8::try_from(name.len()).unwrap_or(u8::MAX);
            sink.write(&[len]);
            sink.write(name.as_bytes().get(..usize::from(len)).unwrap_or_default());
        }
        Key::At(i) => {
            sink.write(&[0]);
            sink.write(&i.to_le_bytes());
        }
    }
}

/// Encodes `value` into `sink`: [`FORMAT`], then its entries, as the root record (unframed).
pub fn encode<T: DigestRecord + ?Sized>(value: &T, sink: &mut dyn Sink) {
    sink.write(FORMAT);
    value.entries(&mut DigestWriter { sink, frame: None });
}

/// [`MachineDigest`] for record types: under a key, a record of its [`DigestRecord::entries`].
macro_rules! digest_record {
    ($($t:ty),+ $(,)?) => {$(
        impl $crate::digest::MachineDigest for $t {
            fn digest(&self, key: $crate::digest::Key, w: &mut $crate::digest::DigestWriter<'_>) {
                w.record(key, |w| $crate::digest::DigestRecord::entries(self, w));
            }
        }
    )+};
}
pub(crate) use digest_record;

/// A struct's digest as a table: each field under its key, in order; after `skip`, the fields that document a value
/// (`cargo xtask check-facts` holds them to a label or evidence). The expanded pattern names every field, so a new
/// field fails to compile until the table writes or skips it. A struct that writes anything but its fields by value (a
/// reference by id) writes its impl out.
macro_rules! digest_fields {
    ($t:ident { $($f:ident => $k:literal),+ $(,)? } $(skip { $($s:ident),+ $(,)? })?) => {
        impl $crate::digest::DigestRecord for $t {
            fn entries(&self, w: &mut $crate::digest::DigestWriter<'_>) {
                let $t { $($f,)+ $($($s: _,)+)? } = self;
                $(w.field($k, $f);)+
            }
        }
        $crate::digest::digest_record!($t);
    };
}
pub(crate) use digest_fields;

/// A fieldless enum's digest: each variant's key (the `match` is exhaustive, so a new variant fails to compile until
/// it has one).
macro_rules! digest_keys {
    ($t:ident { $($v:ident => $k:literal),+ $(,)? }) => {
        impl $crate::digest::DigestRecord for $t {
            fn entries(&self, w: &mut $crate::digest::DigestWriter<'_>) {
                w.variant(match self {
                    $($t::$v => $k,)+
                });
            }
        }
        $crate::digest::digest_record!($t);
    };
}
pub(crate) use digest_keys;

macro_rules! digest_uint {
    ($($t:ty),+) => {$(
        impl MachineDigest for $t {
            fn digest(&self, key: Key, w: &mut DigestWriter<'_>) {
                w.uint(key, u64::from(*self));
            }
        }
    )+};
}
digest_uint!(u8, u16, u32, u64);

impl MachineDigest for usize {
    fn digest(&self, key: Key, w: &mut DigestWriter<'_>) {
        w.uint(key, u64::try_from(*self).unwrap_or(u64::MAX));
    }
}

impl MachineDigest for bool {
    fn digest(&self, key: Key, w: &mut DigestWriter<'_>) {
        w.flag(key, *self);
    }
}

impl MachineDigest for str {
    fn digest(&self, key: Key, w: &mut DigestWriter<'_>) {
        w.text(key, self);
    }
}

/// A reference writes its target. A descriptor that refers to one it does not own (a link's far node, a derived
/// clock's source) writes that one's id instead, in its own impl.
impl<T: MachineDigest + ?Sized> MachineDigest for &T {
    fn digest(&self, key: Key, w: &mut DigestWriter<'_>) {
        (**self).digest(key, w);
    }
}

/// `None` writes nothing.
impl<T: MachineDigest> MachineDigest for Option<T> {
    fn digest(&self, key: Key, w: &mut DigestWriter<'_>) {
        if let Some(v) = self {
            v.digest(key, w);
        }
    }
}

/// A list is a record of its elements by position; an empty one writes nothing.
impl<T: MachineDigest> MachineDigest for [T] {
    fn digest(&self, key: Key, w: &mut DigestWriter<'_>) {
        w.record(key, |w| {
            for (i, v) in self.iter().enumerate() {
                v.digest(Key::At(u32::try_from(i).unwrap_or(u32::MAX)), w);
            }
        });
    }
}

impl<T: MachineDigest, const N: usize> MachineDigest for [T; N] {
    fn digest(&self, key: Key, w: &mut DigestWriter<'_>) {
        self.as_slice().digest(key, w);
    }
}

/// A fact writes the value a machine uses (known or chosen), never its evidence; an unknown fact writes nothing.
impl<T: FactValue + MachineDigest> MachineDigest for Fact<T> {
    fn digest(&self, key: Key, w: &mut DigestWriter<'_>) {
        if let Some(v) = self.value() {
            v.digest(key, w);
        }
    }
}

#[cfg(test)]
mod tests {
    extern crate alloc;
    use alloc::vec::Vec;

    use super::{DigestRecord, DigestWriter, Sink, encode};
    use crate::fact::{Ev, Fact};

    impl Sink for Vec<u8> {
        fn write(&mut self, bytes: &[u8]) {
            self.extend_from_slice(bytes);
        }
    }

    fn bytes<T: DigestRecord>(v: &T) -> Vec<u8> {
        let mut out = Vec::new();
        encode(v, &mut out);
        out
    }

    /// A descriptor before it grows.
    struct Was {
        a: Fact<u32>,
        tag: Fact<&'static str>,
    }

    impl DigestRecord for Was {
        fn entries(&self, w: &mut DigestWriter<'_>) {
            let Was { a, tag } = self;
            w.field("a", a);
            w.field("tag", tag);
        }
    }

    /// The same descriptor grown by optional fields, a list and a record, each absent.
    struct Grown {
        a: Fact<u32>,
        extra: Fact<u64>,
        tag: Fact<&'static str>,
        more: Option<u8>,
        list: &'static [u16],
        inner: Was,
    }

    impl DigestRecord for Grown {
        fn entries(&self, w: &mut DigestWriter<'_>) {
            let Grown {
                a,
                extra,
                tag,
                more,
                list,
                inner,
            } = self;
            w.field("a", a);
            w.field("extra", extra);
            w.field("tag", tag);
            w.field("more", more);
            w.field("list", list);
            w.record("inner".into(), |w| inner.entries(w));
        }
    }

    #[test]
    fn an_absent_field_writes_nothing() {
        let was = Was {
            a: Fact::c(7, "a"),
            tag: Fact::s("x", "b"),
        };
        let grown = Grown {
            a: Fact::c(7, "a"),
            extra: Fact::Unknown("never read"),
            tag: Fact::s("x", "b"),
            more: None,
            list: &[],
            inner: Was {
                a: Fact::Unknown("not here"),
                tag: Fact::Unknown("nor here"),
            },
        };
        assert_eq!(bytes(&was), bytes(&grown));
        // present, it moves
        let grown = Grown { more: Some(0), ..grown };
        assert_ne!(bytes(&was), bytes(&grown));
    }

    #[test]
    fn evidence_never_enters_and_a_value_always_does() {
        const CANDIDATES: &[(u32, Ev)] = &[(1, Ev::u("one")), (7, Ev::d("another"))];
        let known = Was {
            a: Fact::c(7, "measured"),
            tag: Fact::Unknown("why"),
        };
        let contested = Was {
            a: Fact::Candidates {
                values: CANDIDATES,
                chosen: 1,
            },
            tag: Fact::Unknown("another reason"),
        };
        assert_eq!(bytes(&known), bytes(&contested));
        let moved = Was {
            a: Fact::c(8, "measured"),
            tag: Fact::Unknown("why"),
        };
        assert_ne!(bytes(&known), bytes(&moved));
    }

    /// The exact bytes: the format, then each item as `docs/formats/hash-folds.md#the-machine-digest` gives it.
    #[test]
    fn the_bytes_of_record() {
        struct Two;
        impl DigestRecord for Two {
            fn entries(&self, w: &mut DigestWriter<'_>) {
                w.field("n", &0x0102_u16);
                w.record("r".into(), |w| {
                    w.variant("v");
                    w.field("s", "ab");
                    w.field("l", &[true][..]);
                });
            }
        }
        let want: &[u8] = &[
            b'm', b'd', b'1', // the format
            0x04, 1, b'n', 2, 1, 0, 0, 0, 0, 0, 0, // n = 0x0102
            0x01, 1, b'r', // r {
            0x03, 1, b'v', // its value v
            0x06, 1, b's', 2, 0, 0, 0, b'a', b'b', // s = "ab"
            0x01, 1, b'l', 0x05, 0, 0, 0, 0, 0, 1, 0x02, // l [ true ]
            0x02, // }
        ];
        assert_eq!(bytes(&Two), want);
    }
}
