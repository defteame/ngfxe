// SPDX-License-Identifier: MPL-2.0

//! The state cases. Primitives are little-endian at their width and round-trip; a load that runs short, reads a bool
//! that is not one or meets a changed build fact fails, with the first failure reported. The registry refuses an
//! unknown section, a missing model, another version and a short section. The snapshot file refuses another machine,
//! firmware, set of options or die before a model is touched. The context carries pending events by stable id and
//! refuses a save off an instruction boundary. The CPU, poll-detector and panic cases are in their crates.

use ngfxe_emu_core::{CTX_STATE_VERSION, CallbackId, Ctx, ResultCode};
use ngfxe_emu_state::d4sn::{self, SnapId, SnapInfo};
use ngfxe_emu_state::{Framing, Loader, Registry, Saver, SectionSource, load, save};
use ngfxe_emu_state::{Visit, Visitor};

/// A struct of every primitive, with a hand-written visit.
#[derive(Clone, Default, PartialEq, Debug)]
struct Prim {
    a: u8,
    b: u16,
    c: u32,
    d: u64,
    e: i8,
    f: i16,
    g: i32,
    h: i64,
    i: i32,
    j: bool,
    k: u64,
    l: [u8; 5],
    m: [u16; 3],
    n: u32,
    fact: u32,
}

impl Visit for Prim {
    fn visit(&mut self, v: &mut dyn Visitor) {
        v.u8(&mut self.a);
        v.u16(&mut self.b);
        v.u32(&mut self.c);
        v.u64(&mut self.d);
        v.i8(&mut self.e);
        v.i16(&mut self.f);
        v.i32(&mut self.g);
        v.i64(&mut self.h);
        v.i32(&mut self.i);
        v.bool(&mut self.j);
        v.u64(&mut self.k);
        v.bytes(&mut self.l);
        self.m.visit(v);
        v.enum_bits(&mut self.n, 4);
        v.fact(u64::from(self.fact), "the prim's fact");
    }
}

/// The same struct through the derive; its stream must equal the hand-written visit's.
#[derive(ngfxe_emu_state::Visit, Clone, Default, PartialEq, Debug)]
struct PrimDerived {
    #[state]
    a: u8,
    #[state]
    b: u16,
    #[state]
    c: u32,
    #[state]
    d: u64,
    #[state]
    e: i8,
    #[state]
    f: i16,
    #[state]
    g: i32,
    #[state]
    h: i64,
    #[state]
    #[wire(int)]
    i: i32,
    #[state]
    j: bool,
    #[state]
    #[wire(size)]
    k: u64,
    #[whole]
    l: [u8; 5],
    #[state]
    m: [u16; 3],
    #[state]
    #[wire(enum32)]
    n: u32,
    #[fact("the prim's fact")]
    fact: u32,
}

const PRIM_Y: u32 = 7;

fn prim_a() -> Prim {
    Prim {
        a: 0x12,
        b: 0x3456,
        c: 0x789A_BCDE,
        d: 0x0123_4567_89AB_CDEF,
        e: -3,
        f: -1234,
        g: -123_456_789,
        h: -1_234_567_890_123,
        i: -42,
        j: true,
        k: 77,
        l: [1, 2, 3, 4, 5],
        m: [0xAAAA, 0xBBBB, 0xCCCC],
        n: PRIM_Y,
        fact: 0x5EED,
    }
}

#[test]
fn primitives() {
    let mut a = prim_a();
    let s = save("prim", &mut a).unwrap();
    // little-endian at its own width
    assert!(s.len() > 7 && s[0] == 0x12 && s[1] == 0x56 && s[2] == 0x34 && s[3] == 0xDE && s[6] == 0x78);
    let mut b = Prim {
        fact: 0x5EED,
        ..Prim::default()
    };
    load("prim", &mut b, &s).unwrap();
    assert_eq!(a, b);

    // short: the first failure wins, and nothing after it is read
    let mut l = Loader::new("prim", &s[..s.len() - 1]);
    b.visit(&mut l);
    assert_eq!(l.error().map(|e| e.code), Some(ResultCode::ErrFormat));
    // a bool that is not one
    let mut bad = s.clone();
    bad[1 + 2 + 4 + 8 + 1 + 2 + 4 + 8 + 4] = 2;
    let e = load("prim", &mut b, &bad).unwrap_err();
    assert_eq!(e.code, ResultCode::ErrFormat);
    assert_eq!(e.why, "section prim: a bool reads 2");
    // a build fact that differs
    b.fact = 0x5EEE;
    let e = load("prim", &mut b, &s).unwrap_err();
    assert_eq!(e.code, ResultCode::ErrMismatch);
    assert!(e.why.contains("the prim's fact"));
    assert_eq!(
        e.why,
        "prim: the prim's fact is 24301 (0x5EED) in the snapshot and 24302 (0x5EEE) in this machine"
    );

    // the derive writes the hand-written visit's stream
    let a = prim_a();
    let mut d = PrimDerived {
        a: a.a,
        b: a.b,
        c: a.c,
        d: a.d,
        e: a.e,
        f: a.f,
        g: a.g,
        h: a.h,
        i: a.i,
        j: a.j,
        k: a.k,
        l: a.l,
        m: a.m,
        n: a.n,
        fact: a.fact,
    };
    assert_eq!(save("prim", &mut d).unwrap(), s);
    let mut d2 = PrimDerived {
        fact: 0x5EED,
        ..PrimDerived::default()
    };
    load("prim", &mut d2, &s).unwrap();
    assert_eq!(d, d2);
}

/// A registry holds two nodes' sections and the machine's: 256 of them, and refuses the next.
#[test]
fn a_registry_holds_two_nodes_sections() {
    let mut r = Registry::new();
    for i in 0..256 {
        assert_eq!(r.register(&format!("s{i}"), 1).expect("within the capacity"), i);
    }
    let e = r.register("s256", 1).unwrap_err();
    assert_eq!(
        (e.code, e.why.as_str()),
        (ResultCode::ErrNomem, "the registry holds 256 sections")
    );
}

#[test]
fn registry() {
    let mut a = Prim {
        c: 1,
        n: 1,
        fact: 9,
        ..Prim::default()
    };
    let mut b = Prim {
        fact: 9,
        ..Prim::default()
    };
    let mut c = Prim {
        fact: 9,
        ..Prim::default()
    };
    let mut ra = Registry::new();
    ra.register("a", 1).unwrap();
    ra.register("c", 1).unwrap();
    assert_eq!(ra.register("a", 1).unwrap_err().code, ResultCode::ErrInval);
    assert_eq!(ra.register("", 1).unwrap_err().code, ResultCode::ErrInval);
    assert_eq!(ra.register(&"x".repeat(40), 1).unwrap_err().code, ResultCode::ErrInval);
    ra.register(&"x".repeat(39), 1).unwrap();
    let mut xx = Prim {
        fact: 9,
        ..Prim::default()
    };
    let buf = ra.save(&mut [&mut a as &mut dyn Visit, &mut c, &mut xx][..]).unwrap();

    // the same models: loads
    b.c = 0;
    ra.load(&mut [&mut b as &mut dyn Visit, &mut c, &mut xx][..], &buf)
        .unwrap();
    assert_eq!(b.c, 1);

    // a model the snapshot does not carry
    let mut rb = ra.clone();
    rb.register("d", 1).unwrap();
    let mut d = Prim {
        fact: 9,
        ..Prim::default()
    };
    let e = rb
        .load(&mut [&mut b as &mut dyn Visit, &mut c, &mut xx, &mut d][..], &buf)
        .unwrap_err();
    assert_eq!(e.code, ResultCode::ErrMismatch);
    assert_eq!(e.why, "this machine has a model 'd' the snapshot does not carry");

    // ... unless that model is optional: it is left as it is
    let mut rb = ra.clone();
    rb.register_optional("d", 1).unwrap();
    let mut d = Prim {
        c: 7,
        fact: 9,
        ..Prim::default()
    };
    rb.load(&mut [&mut b as &mut dyn Visit, &mut c, &mut xx, &mut d][..], &buf)
        .unwrap();
    assert_eq!(d.c, 7);
    // ... and present, it is loaded like any other
    let buf2 = rb
        .save(&mut [&mut b as &mut dyn Visit, &mut c, &mut xx, &mut d][..])
        .unwrap();
    d.c = 0;
    rb.load(&mut [&mut b as &mut dyn Visit, &mut c, &mut xx, &mut d][..], &buf2)
        .unwrap();
    assert_eq!(d.c, 7);

    // a section this machine has no model for
    let mut rb = Registry::new();
    rb.register("a", 1).unwrap();
    let e = rb.load(&mut [&mut b as &mut dyn Visit][..], &buf).unwrap_err();
    assert_eq!(e.code, ResultCode::ErrMismatch);
    assert_eq!(e.why, "the snapshot has a section 'c' this machine has no model for");

    // another version
    let mut rb = Registry::new();
    rb.register("a", 2).unwrap();
    rb.register("c", 1).unwrap();
    rb.register(&"x".repeat(39), 1).unwrap();
    let e = rb
        .load(&mut [&mut b as &mut dyn Visit, &mut c, &mut xx][..], &buf)
        .unwrap_err();
    assert_eq!(e.code, ResultCode::ErrMismatch);
    assert_eq!(e.why, "'a' was saved by version 1 of its model; this build's is 2");

    // ... unless the model reads that version as its own (a version raised with the same bytes): it loads
    let mut rb = Registry::new();
    rb.register_reading("a", 2, 1, false).unwrap();
    rb.register("c", 1).unwrap();
    rb.register(&"x".repeat(39), 1).unwrap();
    b.c = 0;
    rb.load(&mut [&mut b as &mut dyn Visit, &mut c, &mut xx][..], &buf)
        .unwrap();
    assert_eq!(b.c, 1);
    // ... and saved again, it is the model's own version
    let again = rb.save(&mut [&mut b as &mut dyn Visit, &mut c, &mut xx][..]).unwrap();
    assert_eq!(rb.index(&again).unwrap()[0].as_ref().map(|(_, v)| *v), Some(2));
    // a version older than the oldest it reads is refused as before, and so is a registration reading past its own
    let mut rb = Registry::new();
    rb.register_reading("a", 3, 2, false).unwrap();
    rb.register("c", 1).unwrap();
    rb.register(&"x".repeat(39), 1).unwrap();
    let e = rb
        .load(&mut [&mut b as &mut dyn Visit, &mut c, &mut xx][..], &buf)
        .unwrap_err();
    assert_eq!(e.why, "'a' was saved by version 1 of its model; this build's is 3");
    assert_eq!(
        Registry::new().register_reading("a", 1, 2, false).unwrap_err().code,
        ResultCode::ErrInval
    );

    // a truncated buffer
    let e = ra
        .load(
            &mut [&mut b as &mut dyn Visit, &mut c, &mut xx][..],
            &buf[..buf.len() - 3],
        )
        .unwrap_err();
    assert_eq!(e.code, ResultCode::ErrFormat);
    assert_eq!(
        e.why,
        format!("section {} runs past the end of the snapshot", "x".repeat(39))
    );
}

/// A machine without an option some snapshots have: its one section, and what it found in the option's.
#[derive(Default)]
struct Without {
    own: Prim,
    found: Vec<(usize, u32, u32)>,
    unread: bool,
    loaded: usize,
}

impl SectionSource for Without {
    fn visit_section(&mut self, _: usize, v: &mut dyn Visitor) {
        self.own.visit(v);
    }
    fn visit_gone(&mut self, index: usize, v: &mut dyn Visitor) {
        let mut p = Prim::default();
        if !self.unread {
            p.visit(v);
        }
        self.found.push((index, self.own.c, p.c));
    }
    fn loaded(&mut self) {
        self.loaded += 1;
    }
}

/// A section of an option the machine is without is read to its end after every section it has, wherever the snapshot
/// holds it, and is never saved. Its version and its framing are checked as any section's, before a model is touched.
#[test]
fn a_section_of_an_option_the_machine_is_without() {
    let prim = |c| Prim { c, ..Prim::default() };
    let with = |version: u32| {
        let mut r = Registry::new();
        r.register("option", version).unwrap();
        r.register("a", 1).unwrap();
        r.save(&mut [&mut prim(7) as &mut dyn Visit, &mut prim(5)][..]).unwrap()
    };
    let mut r = Registry::new();
    r.register("a", 1).unwrap();
    let why = |r: &Registry, bytes: &[u8], unread: bool| {
        let mut m = Without {
            unread,
            ..Without::default()
        };
        let e = r.load(&mut m, bytes).unwrap_err();
        assert_eq!(m.loaded, 0);
        (e.code, e.why, m.own.c)
    };
    let unknown = "the snapshot has a section 'option' this machine has no model for";
    assert_eq!(why(&r, &with(2), false), (ResultCode::ErrMismatch, unknown.into(), 0));

    assert_eq!(r.register_gone("option", 2, 1).unwrap(), 0);
    assert_eq!(r.register_gone("option", 2, 1).unwrap_err().code, ResultCode::ErrInval);
    assert_eq!(r.register("option", 2).unwrap_err().code, ResultCode::ErrInval);
    assert_eq!(r.register_gone("a", 1, 1).unwrap_err().code, ResultCode::ErrInval);
    for version in [1, 2] {
        let mut m = Without::default();
        r.load(&mut m, &with(version)).unwrap();
        assert_eq!((m.own.c, &m.found[..], m.loaded), (5, &[(0, 5, 7)][..], 1));
        let again = r.save(&mut m).unwrap();
        assert_eq!(Framing::new(&again).count(), 1, "never saved");
        // a snapshot without it
        r.load(&mut m, &again).unwrap();
        assert_eq!((m.found.len(), m.loaded), (1, 2));
    }
    let newer = "'option' was saved by version 3 of its model; this build's is 2";
    assert_eq!(why(&r, &with(3), false), (ResultCode::ErrMismatch, newer.into(), 0));
    let (code, text, _) = why(&r, &with(2), true);
    assert_eq!(code, ResultCode::ErrFormat);
    assert!(
        text.starts_with("loading option: ") && text.contains("were not read"),
        "{text}"
    );
    // a source that registers one takes it itself
    let e = r.load(&mut [&mut prim(0) as &mut dyn Visit][..], &with(2)).unwrap_err();
    assert_eq!(e.why, "loading option: no section 0 of an option");
}

/// The framing refusals and their texts, and a section a visit reads short or leaves unread.
#[test]
fn registry_framing_refusals() {
    let mut reg = Registry::new();
    reg.register("p", 1).unwrap();
    let mut p = Prim::default();
    let good = reg.save(&mut [&mut p as &mut dyn Visit][..]).unwrap();
    let why = |bytes: &[u8]| {
        let mut q = Prim::default();
        reg.load(&mut [&mut q as &mut dyn Visit][..], bytes).unwrap_err().why
    };
    assert_eq!(why(&good[..3]), "no section count");
    assert_eq!(why(&[1, 0, 0, 0, 1]), "section 0 is cut short");
    assert_eq!(why(&[1, 0, 0, 0, 0, 0]), "section 0 has a bad name");
    assert_eq!(why(&[1, 0, 0, 0, 40, 0]), "section 0 has a bad name");
    assert_eq!(
        why(&[1, 0, 0, 0, 1, 0, b'p', 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]),
        "section 0 has a bad name"
    );
    let mut twice = good.clone();
    twice[0] = 2;
    twice.extend_from_slice(&good[4..]);
    assert_eq!(why(&twice), "section 'p' appears twice");
    let mut trailing = good.clone();
    trailing.push(0);
    assert_eq!(why(&trailing), "1 bytes after the last section");
    // a section one byte longer than its visit: the "not read" refusal
    let mut long = good.clone();
    long.push(0xEE);
    let len_at = 4 + 2 + 1 + 4;
    let n = u64::from_le_bytes(long[len_at..len_at + 8].try_into().unwrap()) + 1;
    long[len_at..len_at + 8].copy_from_slice(&n.to_le_bytes());
    let plen = good.len() - (len_at + 8);
    assert_eq!(
        why(&long),
        format!(
            "loading p: 1 of its {} bytes were not read -- the visit and the section disagree",
            plen + 1
        )
    );
    // a section one byte shorter than its visit
    let mut short = good[..good.len() - 1].to_vec();
    let n = u64::from_le_bytes(short[len_at..len_at + 8].try_into().unwrap()) - 1;
    short[len_at..len_at + 8].copy_from_slice(&n.to_le_bytes());
    assert_eq!(
        why(&short),
        format!(
            "loading p: section p ends after {} bytes; its visit wants more",
            plen - 1
        )
    );
    // a name with a NUL inside compares up to the NUL
    let mut nul = Vec::new();
    nul.extend_from_slice(&1u32.to_le_bytes());
    nul.extend_from_slice(&3u16.to_le_bytes());
    nul.extend_from_slice(b"p\0z");
    nul.extend_from_slice(&good[4 + 2 + 1..]);
    let mut q = Prim::default();
    reg.load(&mut [&mut q as &mut dyn Visit][..], &nul).unwrap();
}

#[test]
fn snapshot_file_four_refusals() {
    let mut reg = Registry::new();
    reg.register("p", 1).unwrap();
    let mut a = Prim {
        c: 77,
        n: 1,
        fact: 3,
        ..Prim::default()
    };
    let id = SnapId {
        machine_config: 1,
        firmware: 2,
        options: 3,
        die: 4,
    };
    let info = SnapInfo {
        id,
        tick: 1000,
        steps: 500,
        payload_len: 0,
    };
    let payload = reg.save(&mut [&mut a as &mut dyn Visit][..]).unwrap();
    let file = d4sn::write(&info, &payload);
    let got = d4sn::read_header(&file, "t.snap").unwrap();
    assert_eq!((got.tick, got.steps), (1000, 500));

    let mut b = Prim {
        fact: 3,
        ..Prim::default()
    };
    let other = [
        SnapId {
            machine_config: 9,
            ..id
        },
        SnapId { firmware: 9, ..id },
        SnapId { options: 9, ..id },
        SnapId { die: 9, ..id },
    ];
    // each refused at the header, before a model is touched: the payload is never handed out
    for o in &other {
        let e = d4sn::open(&file, o, "t.snap").unwrap_err();
        assert_eq!(e.code, ResultCode::ErrMismatch);
    }
    let (_, payload) = d4sn::open(&file, &id, "t.snap").unwrap();
    reg.load(&mut [&mut b as &mut dyn Visit][..], payload).unwrap();
    assert_eq!(b.c, 77);

    // a file that is not one
    let mut bad = file.clone();
    bad[0] = b'X';
    let e = d4sn::open(&bad, &id, "t.snap").unwrap_err();
    assert_eq!(
        (e.code, e.why.as_str()),
        (ResultCode::ErrFormat, "t.snap is not a snapshot")
    );
}

#[test]
fn context_events_by_stable_id_and_only_at_a_boundary() {
    let mut a = Ctx::new("a");
    let mut b = Ctx::new("b");
    let mut c = Ctx::new("c");
    a.sched.register(CallbackId(5), "count").unwrap();
    b.sched.register(CallbackId(5), "count").unwrap();
    a.now = 100;
    a.steps = 90;
    a.sched.post(a.now, 10, CallbackId(5), 1, 2).unwrap();
    a.sched.post(a.now, 30, CallbackId(5), 3, 4).unwrap();

    let sa = save("ctx", &mut a).unwrap();
    assert_eq!(
        sa.len(),
        100 + 2 * 24,
        "the ctx section: 100 bytes and 24 per pending event"
    );
    load("ctx", &mut b, &sa).unwrap();
    assert_eq!(save("ctx", &mut b).unwrap(), sa, "the twin saves identically");
    assert_eq!(b.now, 100);
    b.now = 131;
    let mut fired = 0u32;
    b.run_due(|_, e| fired += e.arg * 100 + u32::from(e.ctx_id));
    assert_eq!(fired, 201 + 403);

    // a machine that registers no such callback refuses the events
    let e = load("ctx", &mut c, &sa).unwrap_err();
    assert_eq!(e.code, ResultCode::ErrMismatch);
    assert_eq!(
        e.why,
        "a pending event names callback id 5, which this machine does not register"
    );

    // not at an instruction boundary
    let cb = a.fx.enter_callback(false);
    let mut s = Saver::new("ctx");
    a.visit(&mut s);
    assert_eq!(s.error().map(|e| e.code), Some(ResultCode::ErrState));
    assert!(a.fx.leave_callback(cb));
    // with an abort pending
    a.fx.abort(ngfxe_emu_core::Abort::default());
    let e = save("ctx", &mut a).unwrap_err();
    assert_eq!((e.code, e.why.as_str()), (ResultCode::ErrState, "an abort is pending"));
    assert_eq!(CTX_STATE_VERSION, 2);
}

/// A model that keeps the version it is told its section was saved under.
struct Told {
    version: Option<u32>,
    x: u32,
}

impl Visit for Told {
    fn visit(&mut self, v: &mut dyn Visitor) {
        self.version = v.saved_version();
        v.u32(&mut self.x);
    }
}

#[test]
fn a_load_is_told_the_version_it_reads_and_a_save_none() {
    let (mut then, mut now) = (Registry::new(), Registry::new());
    then.register("a", 1).unwrap();
    now.register_reading("a", 2, 1, false).unwrap();
    let mut m = Told { version: Some(9), x: 5 };
    let buf = then.save(&mut [&mut m as &mut dyn Visit][..]).unwrap();
    assert_eq!(m.version, None);
    m.x = 0;
    now.load(&mut [&mut m as &mut dyn Visit][..], &buf).unwrap();
    assert_eq!((m.version, m.x), (Some(1), 5));
}
