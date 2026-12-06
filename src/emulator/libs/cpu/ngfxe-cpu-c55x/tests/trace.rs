// SPDX-License-Identifier: MPL-2.0

//! LSD1 (`docs/formats/lsd1.md`) on programs built in code. The tracer's records say what each step did: the bundle
//! and its bytes, the accesses with their values, the registers changed, the vector entered, the idle and the stop.
//! The bytes read back record for record; the register file replayed from the header and the deltas equals the core's
//! at every step; the reader refuses what is not a trace.

mod support;

use ngfxe_cpu_c55x::trace::{Entry, Error, Kind, NREGS, Outcome, Reader, TraceBus, Tracer, WINDOW, id, registers};
use ngfxe_cpu_c55x::{BareBus, C55xBus, Config, Lead3, Mode, Step};
use ngfxe_emu_core::{IrqInputs, Origin, Processor};
use support::{Asm, CODE, PORT16};

/// `MOV #5, AR1; MOV AR1, *abs16(#2000h); MOV *abs16(#2000h), T0; MOV #0, port(#8000h) (K16 into a port);
/// MOV port(#8000h), AR2; NOP; NOP; IDLE`.
fn program() -> Vec<u8> {
    let mut a = Asm::default();
    a.ins("0011110E kkkkDDDD", &[(b'k', 5), (b'D', 9)], None, &[]);
    a.ins("1100SSSS MMMMMMMM", &[(b'S', 9), (b'M', 0x11)], Some(0x2000), &[]);
    a.ins("1010DDDD MMMMMMMM", &[(b'D', 4), (b'M', 0x11)], Some(0x2000), &[]);
    a.ins(
        "11111011 MMMMMMMM KKKKKKKK KKKKKKKK",
        &[(b'M', PORT16), (b'K', 0x0123)],
        Some(0x8000),
        &[],
    );
    a.ins("1010DDDD MMMMMMMM", &[(b'D', 10), (b'M', PORT16)], Some(0x8000), &[]);
    a.ins("0010000E", &[], None, &[]);
    a.ins("0010000E", &[], None, &[]);
    a.ins("01111010 xxxxxxxx xxxxxxxx xxxx110x", &[], None, &[]); // IDLE
    a.ins("0010000E", &[], None, &[]);
    a.bytes
}

fn core() -> (Lead3<TraceBus<BareBus>>, TraceBus<BareBus>) {
    let mut bus = BareBus::new();
    bus.map_ram("ram", 0, 0x2_0000);
    bus.load(CODE, &program());
    // the handlers' page: vector 5's record points at a NOP; RETI stub
    let stub = 0x1_8000;
    let rec = [0x6A, 0x01, 0x80, 0x00];
    bus.load(0x1_0100 + 5 * 8, &rec);
    let mut s = Asm::default();
    s.ins("0010000E", &[], None, &[]);
    s.ins("0100100E xxxxx101", &[], None, &[]);
    bus.load(stub, &s.bytes);
    // ICR: the CPU domain, so the IDLE waits
    bus.io_write(0x0001, 1, Origin::default()).unwrap();
    let mut c: Lead3<TraceBus<BareBus>> = Lead3::new(Config::lead3());
    c.force_pc(CODE);
    let r = c.regs_mut();
    (r.sp, r.ssp, r.sp_init, r.ssp_init, r.ivpd, r.ivph) = (0x3000, 0x3800, true, true, 0x0101, 0x0101);
    r.ier = [1 << 5, 0];
    c.set_mode(Mode::Intm, false);
    (c, TraceBus::new(bus))
}

#[test]
fn the_records_say_what_each_step_did() {
    let (mut c, mut bus) = core();
    let mut t = Tracer::new("synthetic", &c);
    let start = registers(c.regs());
    let mut steps = Vec::new();
    let mut states = vec![start];
    for i in 0..12 {
        if i == 9 {
            c.set_irq_inputs(IrqInputs(1 << 5));
        }
        let s = t.step(&mut c, &mut bus);
        steps.push(s);
        states.push(registers(c.regs()));
        if i == 9 {
            c.set_irq_inputs(IrqInputs::NONE);
        }
    }
    assert_eq!(t.records(), 12);
    let bytes = t.finish();
    let (h, r) = Reader::open(&bytes).unwrap();
    assert_eq!((h.label.as_str(), h.page, h.layout, h.instret), ("synthetic", 1, 1, 0));
    assert_eq!(h.regs, start);
    let recs: Vec<_> = r.map(Result::unwrap).collect();
    assert_eq!(recs.len(), 12);
    // the store and the load: one data write, one data read, the value
    assert_eq!(recs[1].accesses.len(), 1);
    assert_eq!(
        (
            recs[1].accesses[0].kind,
            recs[1].accesses[0].addr,
            recs[1].accesses[0].value
        ),
        (Kind::DataWrite, 0x2000, 5)
    );
    assert_eq!(
        (recs[2].accesses[0].kind, recs[2].accesses[0].value),
        (Kind::DataRead, 5)
    );
    assert_eq!(
        (recs[3].accesses[0].kind, recs[3].accesses[0].addr),
        (Kind::IoWrite, 0x8000)
    );
    assert_eq!(
        (recs[4].accesses[0].kind, recs[4].accesses[0].value),
        (Kind::IoRead, 0x0123)
    );
    // the bundle and its bytes
    let b = recs[0].bundle.unwrap();
    assert_eq!(b.pc, CODE);
    assert_eq!(&b.window[..], &program()[..WINDOW]);
    // the IDLE's step reads ICR; the next steps idle, nothing ran
    assert_eq!(steps[7], Step::Ran);
    assert!(recs[7].accesses.iter().any(|a| a.kind == Kind::IoRead && a.addr == 1));
    assert_eq!(
        (steps[8], recs[8].outcome, recs[8].bundle),
        (Step::Idle, Some(Outcome::Idle), None)
    );
    // the interrupt: vector 5 entered from the pc after the IDLE, its record's bytes, its handler's first bundle
    let e: Entry = recs[9].entry.unwrap();
    assert_eq!(
        (e.vector, e.from, e.record),
        (5, CODE + program().len() as u32 - 1, [0x6A, 0x01, 0x80, 0x00])
    );
    assert_eq!(recs[9].bundle.unwrap().pc, 0x1_8000);
    assert!(
        recs[9].accesses.iter().filter(|a| a.kind == Kind::DataWrite).count() >= 6,
        "the context saved"
    );
    // the register file replayed from the header and the deltas is the core's at every step
    let mut regs = h.regs;
    for (i, rec) in recs.iter().enumerate() {
        for &(r, v) in &rec.regs {
            regs[usize::from(r)] = v;
        }
        assert_eq!(regs, states[i + 1], "step {i}");
    }
    assert_eq!(regs[usize::from(id::AR0 + 1)], 5);
    assert_eq!(regs[usize::from(id::LINES)], 0, "the line fell after the entry");
    assert_eq!(NREGS, 80);
}

#[test]
fn a_stop_is_recorded_and_the_reader_refuses_what_is_not_a_trace() {
    let mut bus = BareBus::new();
    bus.map_ram("ram", 0, 0x2_0000);
    bus.load(CODE, &[0x8A, 0x00, 0x00, 0x00]);
    let mut bus = TraceBus::new(bus);
    let mut c: Lead3<TraceBus<BareBus>> = Lead3::new(Config::lead3());
    c.force_pc(CODE);
    let mut t = Tracer::new("stop", &c);
    assert_eq!(t.step(&mut c, &mut bus), Step::Stopped);
    let bytes = t.finish();
    let (_, r) = Reader::open(&bytes).unwrap();
    let recs: Vec<_> = r.map(Result::unwrap).collect();
    assert_eq!((recs[0].outcome, recs[0].stop), (Some(Outcome::Stopped), Some(CODE)));
    // refusals: the magic, the version, a truncated record, a count that disagrees
    assert_eq!(Reader::open(b"LSD2").err(), Some(Error::Magic));
    let mut v = bytes.clone();
    v[4] = 9;
    assert_eq!(Reader::open(&v).err(), Some(Error::Version(9)));
    let (_, r) = Reader::open(&bytes[..bytes.len() - 12]).unwrap();
    assert!(r.last().unwrap().is_err(), "a short trace");
    let mut c2 = bytes.clone();
    let n = c2.len();
    c2[n - 8] = 7;
    let (_, r) = Reader::open(&c2).unwrap();
    assert_eq!(r.last(), Some(Err(Error::Count(7))));
}

#[test]
fn a_software_interrupt_records_the_vector_record_its_bundle_read() {
    let (mut c, mut bus) = core();
    let mut a = Asm::default();
    a.ins("10010101 0xxkkkkk", &[(b'k', 5)], None, &[]); // INTR #5
    bus.inner.load(CODE, &a.bytes);
    c.flush_code();
    let mut t = Tracer::new("intr", &c);
    assert_eq!(t.step(&mut c, &mut bus), Step::Ran);
    assert_eq!(c.regs().pc, 0x1_8000, "the handler");
    let bytes = t.finish();
    let (_, r) = Reader::open(&bytes).unwrap();
    let recs: Vec<_> = r.map(Result::unwrap).collect();
    let f = recs[0].fetch.unwrap();
    assert_eq!((f.vector, f.record), (5, [0x6A, 0x01, 0x80, 0x00]));
    assert_eq!(recs[0].entry, None, "no boundary entry: the bundle's own flow");
}
