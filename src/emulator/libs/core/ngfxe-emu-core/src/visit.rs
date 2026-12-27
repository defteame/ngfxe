// SPDX-License-Identifier: MPL-2.0

//! The state visit's interface: one function per model, used in both directions, with the format's primitives.
//!
//! A model implements [`Visit`] once: the same code writes its fields when the [`Visitor`] saves and reads them back
//! when it loads, so save and restore cannot drift apart. The primitives fix the format: every value little-endian at
//! its declared width; a `bool` one byte 0/1 (anything else refused on load); an enum a `u32`; a build **fact** saved
//! as a `u64` and *compared* on load, never written (a mismatch refuses). The first failure wins and every later
//! primitive is a no-op, so a visit needs no error checks.
//!
//! The visitors, the registry, the D4SN container and `#[derive(Visit)]` live in `ngfxe-emu-state`. The interface lives
//! here because [`Processor`](crate::Processor) and [`Node`](crate::Node) visit their state and this crate cannot
//! depend on that one. Models name it as `ngfxe_emu_state::{Visit, Visitor}`, which carries the derive.

use alloc::boxed::Box;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;

use ngfxe_digest::fnv::fnv1a64_of;

use crate::result::ResultCode;

/// Why a field is named and not saved.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub enum Skip {
    /// How the machine is built: a pointer, a callback, a table the build filled from a profile.
    Wiring,
    /// Rebuilt on load from the state the visit restores.
    Derived,
    /// Working storage that holds nothing from one call to the next.
    Transient,
    /// The run's script, from its command line: the restored run brings its own.
    Input,
    /// Array slots past a live count.
    Unused,
}

/// A visit's first failure: the result code and the reason.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct VisitError {
    /// The result code.
    pub code: ResultCode,
    /// Why.
    pub why: String,
}

impl fmt::Display for VisitError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.why)
    }
}

impl core::error::Error for VisitError {}

/// A visitor: one direction over one section. Every primitive is built on the raw operations (`raw`, `rest`), so all
/// visitors agree byte for byte.
pub trait Visitor {
    /// Whether this visit loads (restores) rather than saves.
    fn loading(&self) -> bool;
    /// The first failure, if any.
    fn error(&self) -> Option<&VisitError>;
    /// Records a failure; the first one wins.
    fn fail(&mut self, code: ResultCode, why: String);
    /// The section being visited, for messages (`"?"` when none).
    fn section(&self) -> &str;
    /// The version the section being loaded was saved under, as the registry tells its loader; `None` on a save and for
    /// a payload alone. A model that reads an older version than its own ([`Leaf::reading_from`](crate::Leaf::reading_from))
    /// asks it for a field that version did not save.
    fn saved_version(&self) -> Option<u32> {
        None
    }
    /// Raw bytes: saving appends `buf`; loading fills it from the section, or fails. A no-op once failed.
    fn raw(&mut self, buf: &mut [u8]);
    /// The rest of the section, any length (the opaque codec): saving appends `buf`; loading replaces it with every
    /// byte left.
    fn rest(&mut self, buf: &mut Vec<u8>);
    /// A field named and not saved: no bytes; a coverage-keeping visitor may record it.
    fn skip(&mut self, why: Skip) {
        let _ = why;
    }

    /// Names the field the following primitive calls save, until the next name: the schema's `name`
    /// (`ngfxe_emu_state::schema::record`). `#[derive(Visit)]` names every field; a hand-written codec names each call.
    /// No byte depends on it.
    ///
    /// A visit calls `dyn Visitor`'s `field` instead, which calls this only where [`FIELD_NAMES`] holds.
    fn name_field(&mut self, name: &'static str) {
        let _ = name;
    }

    /// Whether no failure has been recorded.
    fn ok(&self) -> bool {
        self.error().is_none()
    }

    /// A `u8`.
    fn u8(&mut self, v: &mut u8) {
        let mut b = [*v];
        self.raw(&mut b);
        if self.ok() {
            *v = b[0];
        }
    }

    /// A `u16`.
    fn u16(&mut self, v: &mut u16) {
        let mut b = v.to_le_bytes();
        self.raw(&mut b);
        if self.ok() {
            *v = u16::from_le_bytes(b);
        }
    }

    /// A `u32`.
    fn u32(&mut self, v: &mut u32) {
        let mut b = v.to_le_bytes();
        self.raw(&mut b);
        if self.ok() {
            *v = u32::from_le_bytes(b);
        }
    }

    /// A `u64`.
    fn u64(&mut self, v: &mut u64) {
        let mut b = v.to_le_bytes();
        self.raw(&mut b);
        if self.ok() {
            *v = u64::from_le_bytes(b);
        }
    }

    /// An `i8`.
    fn i8(&mut self, v: &mut i8) {
        let mut b = v.to_le_bytes();
        self.raw(&mut b);
        if self.ok() {
            *v = i8::from_le_bytes(b);
        }
    }

    /// An `i16`.
    fn i16(&mut self, v: &mut i16) {
        let mut b = v.to_le_bytes();
        self.raw(&mut b);
        if self.ok() {
            *v = i16::from_le_bytes(b);
        }
    }

    /// An `i32`.
    fn i32(&mut self, v: &mut i32) {
        let mut b = v.to_le_bytes();
        self.raw(&mut b);
        if self.ok() {
            *v = i32::from_le_bytes(b);
        }
    }

    /// A C `int` (32 bits on every C target): [`Visitor::i32`]'s bytes, separate only so a schema says `int` where the
    /// recorded schema does (`#[wire(int)]`, hand-written codecs).
    fn int(&mut self, v: &mut i32) {
        self.i32(v);
    }

    /// A C `size_t`, carried as 64 bits on every host: [`Visitor::u64`]'s bytes, separate as [`Visitor::int`] is.
    fn size(&mut self, v: &mut u64) {
        self.u64(v);
    }

    /// An `i64`.
    fn i64(&mut self, v: &mut i64) {
        let mut b = v.to_le_bytes();
        self.raw(&mut b);
        if self.ok() {
            *v = i64::from_le_bytes(b);
        }
    }

    /// A `bool`: one byte 0 or 1; on load anything above 1 refuses (FORMAT).
    fn bool(&mut self, v: &mut bool) {
        let mut x = u8::from(*v);
        self.u8(&mut x);
        if !self.ok() {
            return;
        }
        if x > 1 {
            let why = format!("section {}: a bool reads {}", self.section(), x);
            self.fail(ResultCode::ErrFormat, why);
        } else {
            *v = x != 0;
        }
    }

    /// Raw bytes, whole.
    fn bytes(&mut self, v: &mut [u8]) {
        self.raw(v);
    }

    /// An array of `u16`, in order, stopping at the first failure. Each array primitive (this, the `u32s`, `u64s`,
    /// `i16s` and `bools` below, and [`Visitor::bytes`] for `u8`) is one call, so one schema row; an array of another
    /// element type is visited element by element.
    fn u16s(&mut self, v: &mut [u16]) {
        for x in v {
            if !self.ok() {
                break;
            }
            self.u16(x);
        }
    }

    /// An array of `u32` ([`Visitor::u16s`]).
    fn u32s(&mut self, v: &mut [u32]) {
        for x in v {
            if !self.ok() {
                break;
            }
            self.u32(x);
        }
    }

    /// An array of `u64` ([`Visitor::u16s`]).
    fn u64s(&mut self, v: &mut [u64]) {
        for x in v {
            if !self.ok() {
                break;
            }
            self.u64(x);
        }
    }

    /// An array of `i16` ([`Visitor::u16s`]).
    fn i16s(&mut self, v: &mut [i16]) {
        for x in v {
            if !self.ok() {
                break;
            }
            self.i16(x);
        }
    }

    /// An array of `bool` ([`Visitor::u16s`]).
    fn bools(&mut self, v: &mut [bool]) {
        for x in v {
            if !self.ok() {
                break;
            }
            self.bool(x);
        }
    }

    /// An enum field of `width` bytes (1, 2 or 4), stored as a `u32`; on load a value wider than the field refuses
    /// (FORMAT). Another width refuses (UNSUPPORTED).
    fn enum_bits(&mut self, v: &mut u32, width: u8) {
        if !matches!(width, 1 | 2 | 4) {
            let why = format!("section {}: an enum of {} bytes", self.section(), width);
            self.fail(ResultCode::ErrUnsupported, why);
            return;
        }
        let mut w = *v;
        self.u32(&mut w);
        if self.ok() && self.loading() {
            if width < 4 && (w >> (8 * u32::from(width))) != 0 {
                let why = format!(
                    "section {}: an enum reads {}, wider than its {} bytes",
                    self.section(),
                    w,
                    width
                );
                self.fail(ResultCode::ErrFormat, why);
                return;
            }
            *v = w;
        }
    }

    /// A derived fact of 64 bits, as every build fact ([`Visitor::fact`]) is saved: saving writes `live`; loading
    /// refuses (MISMATCH) when the snapshot's value differs. Never writes a field.
    fn same_u64(&mut self, live: u64, what: &str) {
        let mut v = live;
        self.u64(&mut v);
        if self.ok() && v != live {
            differs(self, v, live, what);
        }
    }

    /// A derived fact of 32 bits.
    fn same_u32(&mut self, live: u32, what: &str) {
        let mut v = live;
        self.u32(&mut v);
        if self.ok() && v != live {
            let why = format!(
                "{}: {} is {} in the snapshot and {} in this machine",
                self.section(),
                what,
                v,
                live
            );
            self.fail(ResultCode::ErrMismatch, why);
        }
    }

    /// A build fact, the field's bits zero-extended from its width ([`Fact`]).
    fn fact(&mut self, live: u64, what: &str) {
        self.same_u64(live, what);
    }

    /// A build fact too big to carry: its length, then its FNV-1a-64.
    fn fact_bytes(&mut self, bytes: &[u8], what: &str) {
        self.same_u64(bytes.len() as u64, what);
        self.same_u64(fnv1a64_of(bytes), what);
    }

    /// A tag between groups of fields: a reader that has drifted fails at the first mark after the drift, which says
    /// where.
    fn mark(&mut self, tag: u32) {
        let mut v = tag;
        self.u32(&mut v);
        if self.ok() && v != tag {
            let why = format!(
                "section {}: mark 0x{:08X} where 0x{:08X} was expected -- the visit and the section disagree",
                self.section(),
                v,
                tag
            );
            self.fail(ResultCode::ErrFormat, why);
        }
    }
}

/// The refusal of a 64-bit fact: `was` in the snapshot, `live` in this machine.
fn differs<V: Visitor + ?Sized>(v: &mut V, was: u64, live: u64, what: &str) {
    let why = format!(
        "{}: {what} is {was} (0x{was:X}) in the snapshot and {live} (0x{live:X}) in this machine",
        v.section(),
    );
    v.fail(ResultCode::ErrMismatch, why);
}

/// Whether this build keeps the names visits give their fields (feature `schema-names`): native builds, where the
/// schema writer runs (`ngfxe snapshot schema`). The web module leaves them out (26 KB of strings and calls, 10 KB
/// brotli); no snapshot byte depends on them.
pub const FIELD_NAMES: bool = cfg!(feature = "schema-names");

impl dyn Visitor + '_ {
    /// Names the field the next primitive calls save ([`Visitor::name_field`]) where [`FIELD_NAMES`] holds; elsewhere
    /// neither the call nor its string is compiled. Every visit names its fields through this.
    #[inline(always)]
    pub fn field(&mut self, name: &'static str) {
        #[cfg(feature = "schema-names")]
        self.name_field(name);
        #[cfg(not(feature = "schema-names"))]
        let _ = name;
    }

    /// A build fact that is 0 where it is unknown, as an address is that the software's signatures don't find: saved
    /// as every fact is ([`Visitor::fact`]). A snapshot that holds 0 loads whatever this machine knows, which stays, so
    /// one saved before the address was known still restores. One that holds a value loads where this machine has the
    /// same.
    pub fn fact_if_known(&mut self, live: u64, what: &str) {
        if self.loading() {
            let mut was = 0;
            self.u64(&mut was);
            if was != 0 && was != live {
                differs(self, was, live, what);
            }
        } else {
            self.fact(live, what);
        }
    }

    /// A build fact of bytes that a snapshot may hold others of: saved as [`Visitor::fact_bytes`] saves it, and a load
    /// reads it and keeps this machine's.
    pub fn fact_bytes_own(&mut self, bytes: &[u8], what: &str) {
        if self.loading() {
            let (mut len, mut sum) = (0, 0);
            self.u64(&mut len);
            self.u64(&mut sum);
        } else {
            self.fact_bytes(bytes, what);
        }
    }

    /// A build fact that a snapshot may hold another value of: saved as every fact is ([`Visitor::fact`]), and a load
    /// takes the snapshot's where `takes` it, else refuses it as [`Visitor::fact`] does. Returns what the machine goes on
    /// with: `live` while saving and after a refusal, else what the snapshot holds.
    pub fn fact_or(&mut self, live: u64, what: &str, takes: impl Fn(u64) -> bool) -> u64 {
        if !self.loading() {
            self.fact(live, what);
            return live;
        }
        let mut was = live;
        self.u64(&mut was);
        if !self.ok() {
            live
        } else if was == live || takes(was) {
            was
        } else {
            differs(self, was, live, what);
            live
        }
    }
}

/// A model's state visit: one function, both directions. Written by hand where the saved layout is not a straight
/// field list (a compat codec), else derived (`#[derive(Visit)]`).
#[diagnostic::on_unimplemented(
    message = "`{Self}` has no state visit",
    label = "`{Self}` does not implement `Visit`",
    note = "derive it (`#[derive(Visit)]`), write its compat codec by hand, or store it in a wire encoding with \
            `#[state] #[wire(...)]`"
)]
pub trait Visit {
    /// Visits every field, in the saved order.
    fn visit(&mut self, v: &mut dyn Visitor);
}

/// An element type an array visit loops over. Implemented for the primitives, fixed arrays of them, and by
/// `#[derive(Visit)]` for structs.
pub trait VisitElem: Sized {
    /// Visits every element of `s`, stopping at the first failure.
    fn visit_slice(s: &mut [Self], v: &mut dyn Visitor);
}

macro_rules! prim {
    ($($t:ident),*) => {$(
        impl Visit for $t {
            fn visit(&mut self, v: &mut dyn Visitor) {
                v.$t(self);
            }
        }
        impl VisitElem for $t {
            fn visit_slice(s: &mut [Self], v: &mut dyn Visitor) {
                for x in s {
                    if !v.ok() {
                        break;
                    }
                    v.$t(x);
                }
            }
        }
    )*};
}
prim!(i8, i32, i64);

/// The element types the format has an array primitive for: a slice of one is that primitive's one call.
macro_rules! prim_array {
    ($($t:ident => $array:ident),*) => {$(
        impl Visit for $t {
            fn visit(&mut self, v: &mut dyn Visitor) {
                v.$t(self);
            }
        }
        impl VisitElem for $t {
            fn visit_slice(s: &mut [Self], v: &mut dyn Visitor) {
                v.$array(s);
            }
        }
    )*};
}
prim_array!(u16 => u16s, u32 => u32s, u64 => u64s, i16 => i16s, bool => bools);

impl Visit for u8 {
    fn visit(&mut self, v: &mut dyn Visitor) {
        v.u8(self);
    }
}

impl VisitElem for u8 {
    fn visit_slice(s: &mut [Self], v: &mut dyn Visitor) {
        v.bytes(s);
    }
}

impl<T: VisitElem, const N: usize> Visit for [T; N] {
    fn visit(&mut self, v: &mut dyn Visitor) {
        T::visit_slice(self, v);
    }
}

impl<T: VisitElem, const N: usize> VisitElem for [T; N] {
    fn visit_slice(s: &mut [Self], v: &mut dyn Visitor) {
        for a in s {
            if !v.ok() {
                break;
            }
            T::visit_slice(a, v);
        }
    }
}

impl<T: VisitElem> Visit for [T] {
    fn visit(&mut self, v: &mut dyn Visitor) {
        T::visit_slice(self, v);
    }
}

impl<T: Visit + ?Sized> Visit for Box<T> {
    fn visit(&mut self, v: &mut dyn Visitor) {
        (**self).visit(v);
    }
}

/// A build fact's value as the format reads it: the field's bytes as an unsigned integer of its width, zero-extended
/// to 64 bits (an `i32` of −1 is `0xFFFF_FFFF`, not `u64::MAX`).
pub trait Fact {
    /// The zero-extended bits.
    fn fact_bits(&self) -> u64;
}

macro_rules! fact_unsigned {
    ($($t:ty),*) => {$(
        impl Fact for $t {
            fn fact_bits(&self) -> u64 {
                u64::from(*self)
            }
        }
    )*};
}
fact_unsigned!(u8, u16, u32, u64, bool);

macro_rules! fact_signed {
    ($($t:ty => $u:ty),*) => {$(
        impl Fact for $t {
            fn fact_bits(&self) -> u64 {
                u64::from(<$u>::from_ne_bytes(self.to_ne_bytes()))
            }
        }
    )*};
}
fact_signed!(i8 => u8, i16 => u16, i32 => u32, i64 => u64);

/// A value's wire encoding (`#[wire(…)]`): a Rust value the saved format stores as the integer `W` (an enum as a
/// `u32`, a narrower integer as a wider one, a two-state enum as a `bool`).
pub trait Wire<W>: Sized {
    /// The wire value.
    fn to_wire(&self) -> W;
    /// The Rust value of `w`; `None` when it has none (a load then refuses).
    fn from_wire(w: W) -> Option<Self>;
}

macro_rules! wire_ints {
    ($($t:ty),*) => {
        wire_ints!(@each [$($t),*] [$($t),*]);
    };
    (@each [$($a:ty),*] $all:tt) => {$(
        wire_ints!(@one $a $all);
    )*};
    (@one $a:ty [$($b:ty),*]) => {$(
        impl Wire<$b> for $a {
            #[allow(clippy::unnecessary_cast)]
            fn to_wire(&self) -> $b {
                // two's complement to the stored width
                *self as $b
            }
            fn from_wire(w: $b) -> Option<Self> {
                <$a>::try_from(w).ok()
            }
        }
    )*};
}
wire_ints!(u8, u16, u32, u64, i8, i16, i32, i64);

impl Wire<bool> for bool {
    fn to_wire(&self) -> bool {
        *self
    }
    fn from_wire(w: bool) -> Option<Self> {
        Some(w)
    }
}

/// `#[fact("why")]` on a field: [`Visitor::fact`].
pub fn visit_fact<T: Fact + ?Sized>(v: &mut dyn Visitor, live: &T, what: &str) {
    v.fact(live.fact_bits(), what);
}

/// `#[fact("why")] #[wire(W)]`: the fact as a field of type `W` holds it.
pub fn visit_fact_as<W: Fact, T: Wire<W>>(v: &mut dyn Visitor, live: &T, what: &str) {
    v.fact(live.to_wire().fact_bits(), what);
}

/// `#[fact("why")] #[wire(bytes)]`: [`Visitor::fact_bytes`] over the field's bytes.
pub fn visit_fact_bytes<T: AsRef<[u8]> + ?Sized>(v: &mut dyn Visitor, live: &T, what: &str) {
    v.fact_bytes(live.as_ref(), what);
}

/// `#[state] #[wire(W)]`: the field stored as the integer `W` ([`Wire`]).
pub fn visit_wire<W: Visit + Copy + fmt::Display, T: Wire<W>>(v: &mut dyn Visitor, field: &mut T, name: &str) {
    let mut w = field.to_wire();
    w.visit(v);
    wire_back(v, field, w, name);
}

/// On a load, puts the wire value `w` just visited into `field`; one with no Rust value refuses (FORMAT) and leaves
/// the field as it was. The `visit_wire*` and `visit_enum` helpers all end here.
fn wire_back<W: Copy + fmt::Display, T: Wire<W>>(v: &mut dyn Visitor, field: &mut T, w: W, name: &str) {
    if v.ok() && v.loading() {
        match T::from_wire(w) {
            Some(x) => *field = x,
            None => {
                let why = format!(
                    "section {}: field `{}` reads {}, which is not one of its values",
                    v.section(),
                    name,
                    w
                );
                v.fail(ResultCode::ErrFormat, why);
            }
        }
    }
}

/// `#[state] #[wire(int)]`: the field stored as an `int` ([`Visitor::int`]).
pub fn visit_wire_int<T: Wire<i32>>(v: &mut dyn Visitor, field: &mut T, name: &str) {
    let mut w = field.to_wire();
    v.int(&mut w);
    wire_back(v, field, w, name);
}

/// `#[state] #[wire(size)]`: the field stored as a `size` ([`Visitor::size`]).
pub fn visit_wire_size<T: Wire<u64>>(v: &mut dyn Visitor, field: &mut T, name: &str) {
    let mut w = field.to_wire();
    v.size(&mut w);
    wire_back(v, field, w, name);
}

/// `#[state] #[wire(enum8|enum16|enum32)]`: [`Visitor::enum_bits`] over an enum field of `width` bytes.
pub fn visit_enum<T: Wire<u32>>(v: &mut dyn Visitor, field: &mut T, width: u8, name: &str) {
    let mut w = field.to_wire();
    v.enum_bits(&mut w, width);
    wire_back(v, field, w, name);
}

/// A fixed buffer saved whole, stale tail past a live count included (`#[whole]`). Implemented for fixed arrays, boxed
/// arrays and slices, never a growable container.
#[diagnostic::on_unimplemented(
    message = "`{Self}` is not a fixed buffer",
    label = "#[whole] saves a fixed buffer whole",
    note = "#[whole] takes `[T; N]`, `Box<[T; N]>` or a boxed slice: fixed-shape state never grows"
)]
pub trait WholeBuffer {}

impl<T, const N: usize> WholeBuffer for [T; N] {}
impl<T> WholeBuffer for [T] {}
impl<T: WholeBuffer + ?Sized> WholeBuffer for Box<T> {}

/// `#[whole]` on a field: the whole buffer, stale bytes and all.
pub fn visit_whole<T: WholeBuffer + Visit + ?Sized>(v: &mut dyn Visitor, field: &mut T) {
    field.visit(v);
}

/// `#[skip(…)]` on a field.
pub fn visit_skip(v: &mut dyn Visitor, why: Skip) {
    v.skip(why);
}

/// How a bounded length's refusal words what it read: `section …: <words> (at most <max>)` ([`visit_len`]).
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub enum Bound<'a> {
    /// `<what> of <n>`.
    Of(&'a str),
    /// `<what> of <n> octets`.
    Octets(&'a str),
    /// `<n> <what>`.
    Count(&'a str),
}

/// A growable container's length or count, saved as a `u32` named `field`; `None` once the visit has failed. A value
/// past `max` refuses (FORMAT) in `words`, on load before anything is taken, so an oversized count never sizes a
/// buffer.
pub fn visit_len(v: &mut dyn Visitor, live: usize, max: usize, field: &'static str, words: Bound<'_>) -> Option<usize> {
    let mut n = live as u32;
    v.field(field);
    v.u32(&mut n);
    if !v.ok() {
        return None;
    }
    if n as usize > max {
        let s = v.section();
        let why = match words {
            Bound::Of(what) => format!("section {s}: {what} of {n} (at most {max})"),
            Bound::Octets(what) => format!("section {s}: {what} of {n} octets (at most {max})"),
            Bound::Count(what) => format!("section {s}: {n} {what} (at most {max})"),
        };
        v.fail(ResultCode::ErrFormat, why);
        return None;
    }
    Some(n as usize)
}

/// A buffer as its length (named `len`, at most `max`: [`visit_len`]) and its octets (named `field`); a load sizes the
/// buffer first.
pub fn visit_bytes(v: &mut dyn Visitor, b: &mut Vec<u8>, max: usize, field: &'static str, words: Bound<'_>) {
    let Some(n) = visit_len(v, b.len(), max, "len", words) else {
        return;
    };
    if v.loading() {
        b.clear();
        b.resize(n, 0);
    }
    v.field(field);
    v.bytes(b);
}

/// A list as its count (named `field`, at most `max`: [`visit_len`]) and its items, each visited by `item` in order
/// until the visit fails; a load first fills the list with that many of `fill`'s. False once the visit has failed.
pub fn visit_list<T>(
    v: &mut dyn Visitor,
    items: &mut Vec<T>,
    max: usize,
    field: &'static str,
    words: Bound<'_>,
    fill: impl FnMut() -> T,
    mut item: impl FnMut(&mut T, &mut dyn Visitor),
) -> bool {
    let Some(n) = visit_len(v, items.len(), max, field, words) else {
        return false;
    };
    if v.loading() {
        items.clear();
        items.resize_with(n, fill);
    }
    for x in items.iter_mut() {
        item(x, v);
        if !v.ok() {
            return false;
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn facts_zero_extend_from_their_width() {
        assert_eq!((-1i32).fact_bits(), 0xFFFF_FFFF);
        assert_eq!(
            (-0x0800_0000i32).fact_bits(),
            0xF800_0000,
            "the alias delta of the raw flash window"
        );
        assert_eq!((-1i8).fact_bits(), 0xFF);
        assert_eq!(true.fact_bits(), 1);
        assert_eq!(7u8.fact_bits(), 7);
    }

    /// A visitor that keeps the names it is given, nothing else.
    struct Names(Vec<&'static str>);

    impl Visitor for Names {
        fn loading(&self) -> bool {
            false
        }
        fn error(&self) -> Option<&VisitError> {
            None
        }
        fn fail(&mut self, _: ResultCode, _: String) {}
        fn section(&self) -> &str {
            "names"
        }
        fn raw(&mut self, _: &mut [u8]) {}
        fn rest(&mut self, _: &mut Vec<u8>) {}
        fn name_field(&mut self, name: &'static str) {
            self.0.push(name);
        }
    }

    #[test]
    fn a_visit_names_its_fields_only_where_the_build_keeps_the_names() {
        let mut n = Names(Vec::new());
        let v: &mut dyn Visitor = &mut n;
        v.field("p->mask");
        let mut x = 7u32;
        x.visit(v);
        let expect: &[&str] = if FIELD_NAMES { &["p->mask"] } else { &[] };
        assert_eq!(n.0, expect, "the web module's build names nothing");
    }

    /// A visitor over bytes: saving appends, loading reads from the front.
    struct Bytes {
        load: bool,
        data: Vec<u8>,
        at: usize,
        err: Option<VisitError>,
    }

    impl Visitor for Bytes {
        fn loading(&self) -> bool {
            self.load
        }
        fn error(&self) -> Option<&VisitError> {
            self.err.as_ref()
        }
        fn fail(&mut self, code: ResultCode, why: String) {
            self.err.get_or_insert(VisitError { code, why });
        }
        fn section(&self) -> &str {
            "t"
        }
        fn raw(&mut self, buf: &mut [u8]) {
            if self.err.is_some() {
                return;
            }
            if !self.load {
                self.data.extend_from_slice(buf);
            } else if let Some(s) = self.data.get(self.at..self.at + buf.len()) {
                buf.copy_from_slice(s);
                self.at += buf.len();
            } else {
                self.fail(ResultCode::ErrFormat, String::from("short"));
            }
        }
        fn rest(&mut self, _: &mut Vec<u8>) {}
    }

    fn lists(v: &mut dyn Visitor, l: &mut Vec<Vec<u8>>) -> bool {
        visit_list(v, l, 2, "l_n", Bound::Of("buffers"), Vec::new, |b, v| {
            visit_bytes(v, b, 3, "b", Bound::Octets("a buffer"));
        })
    }

    #[test]
    fn bounded_lengths_round_trip_and_refuse_past_their_bound() {
        let mut l = alloc::vec![alloc::vec![1u8, 2], alloc::vec![3]];
        let mut s = Bytes {
            load: false,
            data: Vec::new(),
            at: 0,
            err: None,
        };
        assert!(lists(&mut s, &mut l));
        assert_eq!(s.data, [2, 0, 0, 0, 2, 0, 0, 0, 1, 2, 1, 0, 0, 0, 3]);
        let mut back = alloc::vec![alloc::vec![9u8; 9]];
        let mut r = Bytes {
            load: true,
            data: s.data.clone(),
            ..s
        };
        assert!(lists(&mut r, &mut back));
        assert_eq!(back, l);
        // a count, a buffer past its bound: refused in their words, before anything is taken
        let mut r = Bytes {
            load: true,
            data: alloc::vec![3, 0, 0, 0],
            at: 0,
            err: None,
        };
        assert!(!lists(&mut r, &mut back));
        assert_eq!(r.err.unwrap().why, "section t: buffers of 3 (at most 2)");
        assert_eq!(back, l, "the list as it was");
        let mut r = Bytes {
            load: true,
            data: alloc::vec![1, 0, 0, 0, 4, 0, 0, 0],
            at: 0,
            err: None,
        };
        assert!(!lists(&mut r, &mut back));
        assert_eq!(r.err.unwrap().why, "section t: a buffer of 4 octets (at most 3)");
        let mut r = Bytes {
            load: true,
            data: alloc::vec![5, 0, 0, 0],
            at: 0,
            err: None,
        };
        assert_eq!(visit_len(&mut r, 0, 4, "n", Bound::Count("things")), None);
        assert_eq!(r.err.unwrap().why, "section t: 5 things (at most 4)");
    }

    #[test]
    fn wire_conversions_refuse_what_does_not_fit() {
        assert_eq!(<u8 as Wire<u32>>::from_wire(300), None);
        assert_eq!(<u8 as Wire<u32>>::from_wire(255), Some(255));
        assert_eq!(<i32 as Wire<u32>>::to_wire(&-1), u32::MAX);
        assert_eq!(<i8 as Wire<i32>>::from_wire(-128), Some(-128));
    }
}
