// SPDX-License-Identifier: MPL-2.0

//! The Rust schema writer (`ngfxe_emu_state::schema::record`): its rows match the schema file's for the same calls
//! (kind, element width and count, name, offset and length) and its bytes are the saver's. Names: `#[derive(Visit)]`
//! names every field (a struct's `#[schema(prefix = …)]`, a field's `#[schema(name = …)]`), a hand-written codec names
//! each call with `Visitor::field`, a name is sticky until the next, a skip takes one only when given right before it,
//! and a mark names itself. The file: `section` rows first, every row placed in the file, tiling each section
//! (`schema::check`), read back by `Schema::parse`; the layout leaves out the naming rows.

use ngfxe_emu_core::ResultCode;
use ngfxe_emu_state::d4sn::{self, HEADER_BYTES, SnapId, SnapInfo};
use ngfxe_emu_state::diff;
use ngfxe_emu_state::schema::{self, COLUMNS, Recorder, Schema};
use ngfxe_emu_state::{Registry, save};
use ngfxe_emu_state::{Skip, Visit, Visitor};

#[derive(ngfxe_emu_state::Visit, Clone, Default, PartialEq, Debug)]
#[schema(prefix = "r->")]
struct Ring {
    #[fact("a ring's base")]
    base: u32,
    #[state]
    head: u16,
}

#[derive(ngfxe_emu_state::Visit, Clone, Default, PartialEq, Debug)]
#[schema(prefix = "d->")]
struct Dev {
    #[skip(wiring)]
    cb: u8,
    #[schema(name = "d->cfg.depth")]
    #[fact("the FIFO depth")]
    depth: u16,
    #[mark(0x4445_0001)]
    #[state]
    count: u32,
    #[state]
    mask: [u16; 3],
    #[state]
    n_rd: [u64; 2],
    #[whole]
    fifo: [u8; 4],
    #[state]
    seen: [bool; 2],
    #[state]
    level: [i16; 2],
    #[state]
    gprs: [i32; 2],
    #[state]
    #[wire(int)]
    halted: i32,
    #[state]
    #[wire(size)]
    n: u64,
    #[state]
    #[wire(enum32)]
    mode: u32,
    #[state]
    rings: [Ring; 2],
}

fn dev() -> Dev {
    Dev {
        cb: 9,
        depth: 16,
        count: 7,
        mask: [1, 2, 3],
        n_rd: [4, 5],
        fifo: *b"abcd",
        seen: [true, false],
        level: [-1, 2],
        gprs: [-3, 4],
        halted: -1,
        n: 11,
        mode: 2,
        rings: [Ring { base: 0x100, head: 1 }, Ring { base: 0x200, head: 2 }],
    }
}

/// A hand-written codec like the model crates': each call named by its reference expression (in a loop, the same
/// name on every pass), a skip given a name and an unnamed skip.
struct Hand {
    now: u64,
    ev: Vec<(u64, u16)>,
    tag: u32,
}

impl Visit for Hand {
    fn visit(&mut self, v: &mut dyn Visitor) {
        v.skip(Skip::Wiring); // no name given: an unnamed row
        v.field("ctx->now");
        v.u64(&mut self.now);
        let mut n = self.ev.len() as u32;
        v.field("n");
        v.u32(&mut n);
        for e in &mut self.ev {
            v.field("e->deadline");
            v.u64(&mut e.0);
            v.field("e->cb_id");
            v.u16(&mut e.1);
        }
        v.field("q->ev");
        v.skip(Skip::Unused);
        v.mark(0x4354_0001);
        v.field("have_uem ? 1u : 0u");
        v.same_u32(1, "whether a companion is attached");
        v.field("rom->image");
        v.fact_bytes(b"0123456789", "the boot ROM image");
        v.field("(u64)base_bytes");
        v.same_u64(0x1000, "the die as laid (its length)");
        v.field("tag");
        v.u32(&mut self.tag);
    }
}

fn hand() -> Hand {
    Hand {
        now: 1234,
        ev: vec![(10, 1), (20, 2)],
        tag: 5,
    }
}

/// A row as the tests compare it: section, offset, length, kind, elem, count, name, nth, note.
type R = (String, u64, u64, String, u64, u64, String, u64, String);

fn rows_of(s: &Schema) -> Vec<R> {
    s.rows()
        .iter()
        .map(|r| {
            (
                r.section.clone(),
                r.offset,
                r.length,
                r.kind.clone(),
                r.elem,
                r.count,
                r.name.clone(),
                r.nth,
                r.note.clone(),
            )
        })
        .collect()
}

#[allow(
    clippy::too_many_arguments,
    reason = "a row's nine columns, spelled as the schema file spells them"
)]
fn row(
    section: &str,
    offset: u64,
    length: u64,
    kind: &str,
    elem: u64,
    count: u64,
    name: &str,
    nth: u64,
    note: &str,
) -> R {
    (
        section.into(),
        offset,
        length,
        kind.into(),
        elem,
        count,
        name.into(),
        nth,
        note.into(),
    )
}

/// One model as the only section of a registry: its rows, and the registry buffer.
fn record_one(name: &str, m: &mut dyn Visit) -> (Vec<u8>, Schema) {
    let mut reg = Registry::new();
    reg.register(name, 1).unwrap();
    let mut models: [&mut dyn Visit; 1] = [m];
    schema::record(&reg, &mut models[..], HEADER_BYTES as u64).unwrap()
}

#[test]
fn a_derived_struct_s_rows_are_the_recorded_ones() {
    let (buf, s) = record_one("dev", &mut dev());
    // the payload starts after the count, the name's length, the name, the version and the payload's length
    let at0 = (HEADER_BYTES + 4 + 2 + 3 + 4 + 8) as u64;
    let got = rows_of(&s);
    let want = vec![
        row("dev", 0, 92, "section", 1, 92, "dev", 0, ""),
        row("dev", 0, 0, "skip", 0, 0, "d->cb", 0, "WIRING"),
        row("dev", 0, 8, "fact", 8, 1, "d->cfg.depth", 0, "the FIFO depth"),
        row("dev", 8, 4, "mark", 4, 1, "0x44450001u", 0, "0x44450001"),
        row("dev", 12, 4, "u32", 4, 1, "d->count", 0, ""),
        row("dev", 16, 6, "u16s", 2, 3, "d->mask", 0, ""),
        row("dev", 22, 16, "u64s", 8, 2, "d->n_rd", 0, ""),
        row("dev", 38, 4, "bytes", 1, 4, "d->fifo", 0, ""),
        row("dev", 42, 2, "bools", 1, 2, "d->seen", 0, ""),
        row("dev", 44, 4, "i16s", 2, 2, "d->level", 0, ""),
        // there is no i32 array primitive: a visit loops, one row an element, the same name
        row("dev", 48, 4, "i32", 4, 1, "d->gprs", 0, ""),
        row("dev", 52, 4, "i32", 4, 1, "d->gprs", 1, ""),
        row("dev", 56, 4, "int", 4, 1, "d->halted", 0, ""),
        row("dev", 60, 8, "size", 8, 1, "d->n", 0, ""),
        row("dev", 68, 4, "enum", 4, 1, "d->mode", 0, ""),
        // an array of structs: each element's rows under the element struct's names
        row("dev", 72, 8, "fact", 8, 1, "r->base", 0, "a ring's base"),
        row("dev", 80, 2, "u16", 2, 1, "r->head", 0, ""),
        row("dev", 82, 8, "fact", 8, 1, "r->base", 1, "a ring's base"),
        row("dev", 90, 2, "u16", 2, 1, "r->head", 1, ""),
    ];
    assert_eq!(got, want);
    assert_eq!(s.rows()[0].at, at0);
    assert!(
        s.rows().iter().all(|r| r.at == at0 + r.offset),
        "every row's place in the file"
    );
    // the bytes are the saver's
    let mut reg = Registry::new();
    reg.register("dev", 1).unwrap();
    let mut d = dev();
    let mut models: [&mut dyn Visit; 1] = [&mut d];
    assert_eq!(buf, reg.save(&mut models[..]).unwrap());
    assert_eq!(
        &buf[at0 as usize - HEADER_BYTES..],
        save("dev", &mut dev()).unwrap().as_slice()
    );
}

#[test]
fn a_hand_written_codec_s_names_are_its_own() {
    let (_, s) = record_one("ctx", &mut hand());
    let got = rows_of(&s);
    assert_eq!(
        got,
        vec![
            row("ctx", 0, 68, "section", 1, 68, "ctx", 0, ""),
            row("ctx", 0, 0, "skip", 0, 0, "", 0, "WIRING"),
            row("ctx", 0, 8, "u64", 8, 1, "ctx->now", 0, ""),
            row("ctx", 8, 4, "u32", 4, 1, "n", 0, ""),
            row("ctx", 12, 8, "u64", 8, 1, "e->deadline", 0, ""),
            row("ctx", 20, 2, "u16", 2, 1, "e->cb_id", 0, ""),
            row("ctx", 22, 8, "u64", 8, 1, "e->deadline", 1, ""),
            row("ctx", 30, 2, "u16", 2, 1, "e->cb_id", 1, ""),
            row("ctx", 32, 0, "unused", 0, 0, "q->ev", 0, ""),
            row("ctx", 32, 4, "mark", 4, 1, "0x43540001u", 0, "0x43540001"),
            row(
                "ctx",
                36,
                4,
                "same_u32",
                4,
                1,
                "have_uem ? 1u : 0u",
                0,
                "whether a companion is attached"
            ),
            row("ctx", 40, 16, "fact_bytes", 8, 2, "rom->image", 0, "the boot ROM image"),
            row(
                "ctx",
                56,
                8,
                "same_u64",
                8,
                1,
                "(u64)base_bytes",
                0,
                "the die as laid (its length)"
            ),
            row("ctx", 64, 4, "u32", 4, 1, "tag", 0, ""),
        ]
    );
    // cbytes: the object's size for a value, the table's for fact_bytes, none for same_* and mark
    let cb: Vec<u64> = s.rows().iter().map(|r| r.cbytes).collect();
    assert_eq!(cb, [0, 0, 8, 4, 8, 2, 8, 2, 0, 0, 0, 10, 0, 4]);
}

#[test]
fn a_name_is_sticky_and_a_skip_takes_only_a_fresh_one() {
    struct Sticky;
    impl Visit for Sticky {
        fn visit(&mut self, v: &mut dyn Visitor) {
            v.field("d->a");
            v.u8(&mut 1);
            v.u8(&mut 2); // unnamed: takes the last name
            v.skip(Skip::Derived); // not given a name right before it: unnamed
            v.field("d->b");
            v.skip(Skip::Transient);
            v.u8(&mut 3); // the skip took the name: sticky still
        }
    }
    let (_, s) = record_one("s", &mut Sticky);
    let names: Vec<(&str, &str, u64)> = s
        .rows()
        .iter()
        .skip(1)
        .map(|r| (r.kind.as_str(), r.name.as_str(), r.nth))
        .collect();
    assert_eq!(
        names,
        [
            ("u8", "d->a", 0),
            ("u8", "d->a", 1),
            ("skip", "", 0),
            ("skip", "d->b", 0),
            ("u8", "d->b", 0)
        ]
    );
}

#[test]
fn the_file_tiles_reads_back_and_lays_out() {
    let mut reg = Registry::new();
    reg.register("ctx", 2).unwrap();
    reg.register("dev", 1).unwrap();
    let (mut h, mut d) = (hand(), dev());
    let mut models: [&mut dyn Visit; 2] = [&mut h, &mut d];
    let (payload, s) = schema::record(&reg, &mut models[..], HEADER_BYTES as u64).unwrap();
    let info = SnapInfo {
        id: SnapId::default(),
        tick: 1,
        steps: 1,
        payload_len: 0,
    };
    let file = d4sn::write(&info, &payload);
    let snap = d4sn::File::parse(&file, "t.snap").unwrap();
    assert_eq!(
        schema::check(&snap, &s, 20),
        Vec::<String>::new(),
        "the rows tile the file"
    );
    assert_eq!(s.sections().count(), 2);
    assert_eq!(s.rows()[1].line, 3, "a row's line in the file (the header is line 1)");
    // the text is the schema file's format, and reads back row for row
    let text = s.to_tsv();
    assert!(text.starts_with(&(COLUMNS.join("\t") + "\n")));
    assert!(text.ends_with('\n') && !text.contains('\r'));
    let back = Schema::parse(&text).unwrap();
    assert_eq!(back.rows(), s.rows());
    // the field a byte is in, and the diff names it
    assert_eq!(s.field("dev", 17).unwrap().name, "d->mask");
    let mut d2 = dev();
    d2.mask[1] = 9;
    let mut h2 = hand();
    let mut models2: [&mut dyn Visit; 2] = [&mut h2, &mut d2];
    let other = d4sn::write(&info, &reg.save(&mut models2[..]).unwrap());
    let ds = diff::files(
        &snap,
        &d4sn::File::parse(&other, "u.snap").unwrap(),
        Some(&s),
        &diff::DiffOptions::default(),
    );
    assert_eq!(
        ds.iter().map(ToString::to_string).collect::<Vec<_>>(),
        ["dev+18: d->mask (u16s): A [1] 2 (0x2), B [1] 9 (0x9)"]
    );
    // the layout: every row but the naming ones, the value-free columns
    let layout = s.layout();
    assert_eq!(
        layout.lines().count(),
        s.rows().iter().filter(|r| !r.is_naming()).count()
    );
    assert!(layout.lines().all(|l| l.split('\t').count() == 9));
    assert!(layout.contains("dev\t1\t16\t6\t"), "{layout}");
    assert!(!layout.contains("WIRING") && !layout.contains("\tskip\t"));
}

#[test]
fn a_visit_that_fails_fails_the_schema() {
    struct Refuse;
    impl Visit for Refuse {
        fn visit(&mut self, v: &mut dyn Visitor) {
            v.field("x");
            v.u8(&mut 1);
            v.fail(ResultCode::ErrState, "not at an instruction boundary".into());
            v.u8(&mut 2);
        }
    }
    let mut reg = Registry::new();
    reg.register("ctx", 1).unwrap();
    let mut r = Refuse;
    let mut models: [&mut dyn Visit; 1] = [&mut r];
    let e = schema::record(&reg, &mut models[..], 64).unwrap_err();
    assert_eq!(
        (e.code, e.why.as_str()),
        (ResultCode::ErrState, "saving ctx: not at an instruction boundary")
    );
    // a recorder alone: nothing after the failure
    let mut rec = Recorder::new(Vec::new(), 0);
    rec.begin("s", 1);
    Refuse.visit(&mut rec);
    rec.end();
    let (bytes, rows, err) = rec.into_parts();
    assert_eq!(bytes, [1]);
    assert_eq!(rows.len(), 2, "the section's row and the call before the failure");
    assert!(err.is_some());
}

/// The layout comparison's negative control: a codec that loses a name, or calls a scalar where the reference calls
/// the array primitive, writes the same bytes and a different layout.
#[test]
fn a_missing_name_or_a_loop_changes_the_layout_not_the_bytes() {
    struct Good([u16; 3], u32);
    impl Visit for Good {
        fn visit(&mut self, v: &mut dyn Visitor) {
            v.field("d->mask");
            v.u16s(&mut self.0);
            v.field("d->n");
            v.u32(&mut self.1);
        }
    }
    struct Unnamed([u16; 3], u32);
    impl Visit for Unnamed {
        fn visit(&mut self, v: &mut dyn Visitor) {
            v.field("d->mask");
            v.u16s(&mut self.0);
            v.u32(&mut self.1); // the label lost: named d->mask
        }
    }
    struct Looped([u16; 3], u32);
    impl Visit for Looped {
        fn visit(&mut self, v: &mut dyn Visitor) {
            for x in &mut self.0 {
                v.field("d->mask");
                v.u16(x); // the reference calls u16s once
            }
            v.field("d->n");
            v.u32(&mut self.1);
        }
    }
    let (bg, sg) = record_one("d", &mut Good([1, 2, 3], 4));
    let (bu, su) = record_one("d", &mut Unnamed([1, 2, 3], 4));
    let (bl, sl) = record_one("d", &mut Looped([1, 2, 3], 4));
    assert_eq!((&bg, &bg), (&bu, &bl), "the bytes are the same");
    assert_ne!(sg.layout(), su.layout());
    assert_ne!(sg.layout(), sl.layout());
    assert_eq!(
        sl.rows().len(),
        5,
        "three u16 rows where the reference visit writes one u16s row"
    );
}
