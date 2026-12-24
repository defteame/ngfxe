// SPDX-License-Identifier: MPL-2.0

//! `#[derive(Visit)]`: each attribute's encoding in declaration order, marks, facts compared and never written, wire
//! widths, whole buffers with stale tails, nesting, arrays of structs, and tuple, generic and unit structs.

use ngfxe_emu_core::ResultCode;
use ngfxe_emu_state::{Hasher, Sizer, hash, load, save};
use ngfxe_emu_state::{Visit, Visitor, Wire};

/// A `u32` enum on the wire, as a Rust enum.
#[derive(Copy, Clone, PartialEq, Eq, Debug, Default)]
enum Mode {
    #[default]
    Idle,
    Busy,
    Done,
}

impl Wire<u32> for Mode {
    fn to_wire(&self) -> u32 {
        *self as u32
    }
    fn from_wire(w: u32) -> Option<Self> {
        match w {
            0 => Some(Mode::Idle),
            1 => Some(Mode::Busy),
            2 => Some(Mode::Done),
            _ => None,
        }
    }
}

#[derive(ngfxe_emu_state::Visit, Clone, Default, PartialEq, Debug)]
struct Inner {
    #[state]
    x: u16,
    #[skip(transient)]
    scratch: u32,
}

#[derive(ngfxe_emu_state::Visit, Clone, Default, PartialEq, Debug)]
struct Model {
    #[fact("the FIFO depth")]
    depth: u16,
    #[mark(0x4D4F_0001)]
    #[state]
    count: u32,
    #[whole]
    fifo: [u8; 6],
    #[state]
    #[wire(enum8)]
    mode: Mode,
    #[state]
    #[wire(bool8)]
    on: bool,
    #[state]
    #[wire(u32)]
    narrow: u8,
    #[state]
    inner: Inner,
    #[state]
    pair: [Inner; 2],
    #[whole]
    big: Box<[u16; 3]>,
    #[fact("a signed offset")]
    #[wire(i32)]
    delta: i64,
    #[fact("the table")]
    #[wire(bytes)]
    table: [u8; 3],
    #[skip(wiring)]
    hook: usize,
    #[skip(derived)]
    cache: u64,
    #[skip(input)]
    script: u32,
    #[mark(0x4D4F_0002)]
    #[skip(transient)]
    tail: (),
}

fn model() -> Model {
    Model {
        depth: 6,
        count: 0x0102_0304,
        fifo: *b"ab\xEE\xEE\xEE\xEE",
        mode: Mode::Done,
        on: true,
        narrow: 0x7F,
        inner: Inner { x: 0x1122, scratch: 9 },
        pair: [Inner { x: 1, scratch: 0 }, Inner { x: 2, scratch: 0 }],
        big: Box::new([0xA1A2, 0xB1B2, 0xC1C2]),
        delta: -0x0800_0000,
        table: [1, 2, 3],
        hook: 0xDEAD,
        cache: 77,
        script: 5,
        tail: (),
    }
}

fn fresh() -> Model {
    Model {
        depth: 6,
        delta: -0x0800_0000,
        table: [1, 2, 3],
        ..Model::default()
    }
}

#[test]
fn the_stream_is_the_primitives_in_declaration_order() {
    let mut m = model();
    let s = save("model", &mut m).unwrap();
    let mut want = Vec::new();
    want.extend_from_slice(&6u64.to_le_bytes()); // depth: a fact is a u64
    want.extend_from_slice(&0x4D4F_0001u32.to_le_bytes()); // the mark before `count`
    want.extend_from_slice(&0x0102_0304u32.to_le_bytes());
    want.extend_from_slice(b"ab\xEE\xEE\xEE\xEE"); // the whole FIFO, stale tail and all
    want.extend_from_slice(&2u32.to_le_bytes()); // an 8-bit enum stored as u32
    want.push(1); // a one-byte bool
    want.extend_from_slice(&0x7Fu32.to_le_bytes()); // a u8 stored as a u32
    want.extend_from_slice(&0x1122u16.to_le_bytes()); // inner.x; inner.scratch skipped
    want.extend_from_slice(&1u16.to_le_bytes());
    want.extend_from_slice(&2u16.to_le_bytes());
    for w in [0xA1A2u16, 0xB1B2, 0xC1C2] {
        want.extend_from_slice(&w.to_le_bytes());
    }
    want.extend_from_slice(&0xF800_0000u64.to_le_bytes()); // an i32 fact, zero-extended from 32 bits
    want.extend_from_slice(&3u64.to_le_bytes()); // fact_bytes: the length ...
    let fnv = ngfxe_digest::fnv::fnv1a64_of(&[1, 2, 3]);
    want.extend_from_slice(&fnv.to_le_bytes()); // ... and the FNV-1a-64
    want.extend_from_slice(&0x4D4F_0002u32.to_le_bytes()); // the trailing mark
    assert_eq!(s, want);

    // the hasher sees exactly the saver's bytes, and counts them
    let mut h = Hasher::new("model");
    m.visit(&mut h);
    assert_eq!(h.finish().unwrap(), (ngfxe_digest::fnv::fnv1a64_of(&s), s.len() as u64));
    assert_eq!(hash("model", &mut m).unwrap().1, s.len() as u64);

    // the sizer counts them, and the rest of a section as well
    let mut z = Sizer::new("model");
    m.visit(&mut z);
    z.rest(&mut vec![0; 3]);
    assert_eq!(z.finish().unwrap(), s.len() + 3);
}

#[test]
fn a_load_restores_state_and_leaves_facts_and_skips_alone() {
    let mut a = model();
    let s = save("model", &mut a).unwrap();
    let mut b = fresh();
    b.hook = 1;
    b.cache = 2;
    b.script = 3;
    b.inner.scratch = 4;
    load("model", &mut b, &s).unwrap();
    assert_eq!(b.count, a.count);
    assert_eq!(b.fifo, a.fifo);
    assert_eq!((b.mode, b.on, b.narrow), (Mode::Done, true, 0x7F));
    assert_eq!(b.inner.x, 0x1122);
    assert_eq!(b.pair, a.pair);
    assert_eq!(b.big, a.big);
    assert_eq!(
        (b.hook, b.cache, b.script, b.inner.scratch),
        (1, 2, 3, 4),
        "skips are not touched"
    );
    assert_eq!(save("model", &mut b).unwrap(), s, "the twin saves identically");
}

#[test]
fn facts_refuse_a_different_machine() {
    let mut a = model();
    let s = save("model", &mut a).unwrap();
    let mut b = fresh();
    b.depth = 8;
    let e = load("model", &mut b, &s).unwrap_err();
    assert_eq!(e.code, ResultCode::ErrMismatch);
    assert_eq!(
        e.why,
        "model: the FIFO depth is 6 (0x6) in the snapshot and 8 (0x8) in this machine"
    );
    assert_eq!(b.count, 0, "nothing after the refusal was read");
    let mut b = fresh();
    b.table = [1, 2, 4];
    assert_eq!(load("model", &mut b, &s).unwrap_err().code, ResultCode::ErrMismatch);
}

#[test]
fn wire_encodings_refuse_values_the_rust_type_cannot_hold() {
    let mut a = model();
    let s = save("model", &mut a).unwrap();
    let mode_at = 8 + 4 + 4 + 6;
    // 3 is no Mode
    let mut bad = s.clone();
    bad[mode_at] = 3;
    let e = load("model", &mut fresh(), &bad).unwrap_err();
    assert_eq!(
        e.why,
        "section model: field `mode` reads 3, which is not one of its values"
    );
    // an 8-bit enum reading 0x100 is wider than its byte (the loader's check)
    let mut bad = s.clone();
    bad[mode_at + 1] = 1;
    let e = load("model", &mut fresh(), &bad).unwrap_err();
    assert_eq!(e.why, "section model: an enum reads 258, wider than its 1 bytes");
    // a bool of 2
    let mut bad = s.clone();
    bad[mode_at + 4] = 2;
    assert_eq!(
        load("model", &mut fresh(), &bad).unwrap_err().why,
        "section model: a bool reads 2"
    );
    // a u8 stored as u32 reading 0x100
    let mut bad = s.clone();
    bad[mode_at + 5 + 1] = 1;
    let e = load("model", &mut fresh(), &bad).unwrap_err();
    assert_eq!(
        e.why,
        "section model: field `narrow` reads 383, which is not one of its values"
    );
    // a drifted mark
    let mut bad = s.clone();
    bad[8] ^= 0xFF;
    let e = load("model", &mut fresh(), &bad).unwrap_err();
    assert_eq!(
        e.why,
        "section model: mark 0x4D4F00FE where 0x4D4F0001 was expected -- the visit and the section disagree"
    );
}

#[derive(ngfxe_emu_state::Visit, Clone, Default, PartialEq, Debug)]
struct Tuple(#[state] u8, #[skip(wiring)] u64, #[state] [u32; 2]);

#[derive(ngfxe_emu_state::Visit, Clone, Default, PartialEq, Debug)]
struct Generic<T: Visit> {
    #[state]
    t: T,
    #[fact("n")]
    n: u8,
}

#[derive(ngfxe_emu_state::Visit, Clone, Default, PartialEq, Debug)]
struct Unit;

#[test]
fn tuple_generic_and_unit_structs() {
    let mut t = Tuple(7, 99, [1, 2]);
    let s = save("t", &mut t).unwrap();
    assert_eq!(s, [7, 1, 0, 0, 0, 2, 0, 0, 0]);
    let mut u = Tuple::default();
    load("t", &mut u, &s).unwrap();
    assert_eq!(u, Tuple(7, 0, [1, 2]));

    let mut g = Generic { t: 0x55u8, n: 1 };
    assert_eq!(save("g", &mut g).unwrap(), [0x55, 1, 0, 0, 0, 0, 0, 0, 0]);
    assert!(save("u", &mut Unit).unwrap().is_empty());
}

/// A loading visitor that reads 0xFF for every byte and never fails.
struct Refuse;

impl Visitor for Refuse {
    fn loading(&self) -> bool {
        true
    }
    fn error(&self) -> Option<&ngfxe_emu_state::VisitError> {
        None
    }
    fn fail(&mut self, _: ResultCode, _: String) {}
    fn section(&self) -> &str {
        "refuse"
    }
    fn raw(&mut self, buf: &mut [u8]) {
        buf.fill(0xFF);
    }
    fn rest(&mut self, _: &mut Vec<u8>) {}
}

#[test]
fn a_loader_writes_what_it_reads() {
    // every state field reads all ones (facts are only compared)
    let mut m = fresh();
    m.visit(&mut Refuse);
    assert_eq!(m.count, 0xFFFF_FFFF);
    assert_eq!(m.fifo, [0xFF; 6]);
}
