// SPDX-License-Identifier: MPL-2.0

//! The blocks TIKU's die names, one per DSP (the API control words, the timer and the serial port), against Nokia's
//! register tool's rows ("TikuEdge v1.1"), and TIKU's revision of the RHEA bridge.

use ngfxe_device_bench::{Bench, Recorder, assert_rows};
use ngfxe_emu_bus::{Device, RegTable};
use ngfxe_emu_core::{AccessAttrs, MasterId, NetId, ResetKind, Width};
use ngfxe_emu_state::{load, save};
use ngfxe_ip_lead3::api::{self, Api};
use ngfxe_ip_lead3::dspsio::{self, DspSio};
use ngfxe_ip_lead3::dsptimer::{self, DspTimer};
use ngfxe_ip_lead3::rhea::{self, Rhea};

/// The DSP agent's bus master.
const DSP: MasterId = MasterId(2);
/// The net a ring raises in these tests.
const API_INT: NetId = NetId(7);

/// A bench whose accesses come from the DSP's call site with no attributes, by either master.
fn bench(name: &'static str) -> Bench {
    let mut b = Bench::new(name).origin(0x0000_0A46, 0, 0x13);
    b.attrs = AccessAttrs::NONE;
    b
}

/// The bench from `master`: the DSP through its I/O space (the RHEA dual view), the MCU through its data space.
fn from(b: &mut Bench, master: MasterId) -> &mut Bench {
    if master == DSP { b.as_dsp(DSP) } else { b.as_mcu() }
}

fn rd<D: Device>(b: &mut Bench, d: &mut D, master: MasterId, off: u32) -> u32 {
    from(b, master).rd16(d, off)
}

fn wr<D: Device>(b: &mut Bench, d: &mut D, master: MasterId, off: u32, v: u32) {
    from(b, master).wr16(d, off, v);
}

/// A block's table holds exactly the tool's rows, `(offset, name, access code)` with 3 read and written and 2 written
/// only, and its window is two bytes a row.
fn table_is_the_tools<T>(regs: &RegTable<T>, size: u32, rows: &[(u32, &str, u32)]) {
    assert_rows(regs, "", rows, |_, code| (code == 3, true));
    assert_eq!(regs.slots.len() as u32 * 2, size);
    assert_eq!(rows.len() as u32 * 2, size);
}

/// The three tables are the tool's, at the bases TIKU's die gives them.
#[test]
fn the_tables_are_the_tools() {
    table_is_the_tools(&api::REGS, api::SIZE, &[(0x00, "API_IR", 2), (0x02, "API_SR", 3)]);
    table_is_the_tools(
        &dsptimer::REGS,
        dsptimer::SIZE,
        &[(0x00, "DSPTIMTIM", 3), (0x02, "DSPTIMPRD", 3), (0x04, "DSPTIMTCR", 3)],
    );
    table_is_the_tools(
        &dspsio::REGS,
        dspsio::SIZE,
        &[(0x00, "DSPSIODRR", 3), (0x02, "DSPSIODXR", 3), (0x04, "DSPSIOSPC", 3)],
    );
}

/// A write to `API_IR` rings: the wired net raised, the ring counted by side and its word kept; a read of it is the
/// table's write-only read; with no net wired a ring raises nothing.
#[test]
fn the_doorbell_rings_its_net() {
    let mut b = bench("lead3-api");
    let mut d = Api::new(DSP, Some(API_INT));
    wr(&mut b, &mut d, MasterId::MCU, api::IR, 0x0001);
    wr(&mut b, &mut d, DSP, api::IR, 0x0002);
    assert_eq!(b.fab.raised(), [API_INT.0, API_INT.0]);
    assert_eq!((d.n_rings, d.ir), ([1, 1], 0x0002));
    let _ = rd(&mut b, &mut d, MasterId::MCU, api::IR);
    assert_eq!(b.cx.fx.counters_mut().n_wo_reads, 1);
    let mut quiet = Api::new(DSP, None);
    b.fab = Recorder::default();
    wr(&mut b, &mut quiet, MasterId::MCU, api::IR, 1);
    assert!(b.fab.log.is_empty());
    assert_eq!(quiet.n_rings, [1, 0]);
}

/// The 6230's use of `API_SR` (05.50): read, or'd with 0 and written back. The latch keeps its value, nothing rings,
/// and the DSP's accesses are counted apart.
#[test]
fn the_6230s_api_sr_read_modify_write() {
    let mut b = bench("lead3-api-sr");
    let mut d = Api::new(DSP, Some(API_INT));
    wr(&mut b, &mut d, DSP, api::SR, 0x0040);
    let v = rd(&mut b, &mut d, MasterId::MCU, api::SR);
    wr(&mut b, &mut d, MasterId::MCU, api::SR, v);
    assert_eq!(
        (d.sr, d.n_rings, d.n_sr_rd, d.n_sr_wr),
        (0x0040, [0, 0], [1, 0], [1, 1])
    );
    assert!(b.fab.log.is_empty());
    assert_eq!(d.peek(api::SR, Width::W16), Some(0x0040));
    let mut line = String::new();
    d.report(&mut line).unwrap();
    assert!(
        line.starts_with("api        SR=0x0040; rings by the MCU 0, by the DSP 0"),
        "{line}"
    );
}

/// The timer and the serial port: latches for both masters, counted apart; the count does not run.
#[test]
fn the_timer_and_the_serial_port_latch() {
    let mut b = bench("lead3-tim-sio");
    let mut t = DspTimer::new(DSP);
    wr(&mut b, &mut t, DSP, dsptimer::PRD, 0x1F3F);
    wr(&mut b, &mut t, DSP, dsptimer::TIM, 0x1F3F);
    wr(&mut b, &mut t, DSP, dsptimer::TCR, 0x0020);
    assert_eq!(rd(&mut b, &mut t, DSP, dsptimer::TIM), 0x1F3F, "the count does not run");
    assert_eq!(rd(&mut b, &mut t, MasterId::MCU, dsptimer::TCR), 0x0020);
    assert_eq!((t.n_wr[0], t.n_rd[0], t.n_rd[2]), ([0, 1], [0, 1], [1, 0]));
    let mut s = DspSio::new(DSP);
    wr(&mut b, &mut s, DSP, dspsio::SPC, 0x00C8);
    wr(&mut b, &mut s, DSP, dspsio::DXR, 0x5A5A);
    assert_eq!(rd(&mut b, &mut s, DSP, dspsio::DRR), 0, "nothing is received");
    assert_eq!((s.latch(dspsio::DXR), s.latch(dspsio::SPC)), (0x5A5A, 0x00C8));
    assert!(b.fab.log.is_empty());
    let c = b.cx.fx.counters_mut();
    assert_eq!((c.n_unknown_reads, c.n_unknown_writes), (0, 0));
}

/// A reset clears the latches and keeps the counters; each section round-trips.
#[test]
fn resets_and_sections() {
    let mut b = bench("lead3-tiku-sections");
    let mut d = Api::new(DSP, Some(API_INT));
    wr(&mut b, &mut d, MasterId::MCU, api::SR, 3);
    wr(&mut b, &mut d, MasterId::MCU, api::IR, 1);
    let bytes = save(api::SECTION.name, &mut d).unwrap();
    assert_eq!(bytes.len(), 2 + 2 + 3 * 2 * 8);
    let mut back = Api::new(DSP, Some(API_INT));
    load(api::SECTION.name, &mut back, &bytes).unwrap();
    assert_eq!(back, d);
    Device::reset(&mut back, ResetKind::PowerOn, &mut b.cx);
    assert_eq!((back.sr, back.ir, back.n_rings), (0, 0, [1, 0]));

    let mut t = DspTimer::new(DSP);
    wr(&mut b, &mut t, DSP, dsptimer::PRD, 9);
    let bytes = save(dsptimer::SECTION.name, &mut t).unwrap();
    assert_eq!(bytes.len(), 3 * 2 + 2 * 3 * 2 * 8);
    let mut back = DspTimer::new(DSP);
    load(dsptimer::SECTION.name, &mut back, &bytes).unwrap();
    assert_eq!(back, t);
    Device::reset(&mut back, ResetKind::PowerOn, &mut b.cx);
    assert_eq!((back.latch(dsptimer::PRD), back.n_wr[1]), (0, [0, 1]));

    let mut s = DspSio::new(DSP);
    wr(&mut b, &mut s, DSP, dspsio::DXR, 9);
    let bytes = save(dspsio::SECTION.name, &mut s).unwrap();
    assert_eq!(bytes.len(), 3 * 2 + 2 * 3 * 2 * 8);
    let mut back = DspSio::new(DSP);
    load(dspsio::SECTION.name, &mut back, &bytes).unwrap();
    assert_eq!(back, s);
    Device::reset(&mut back, ResetKind::PowerOn, &mut b.cx);
    assert_eq!((back.latch(dspsio::DXR), back.n_wr[1]), (0, [0, 1]));
}

/// TIKU's RHEA bridge (`rhea::tiku`): a write of `RHEA_ICR` sets `RHEA_ISTR` to it; other writes only latch, and the
/// UPP's bridge leaves ISTR as written.
#[test]
fn tikus_rhea_istr_follows_icr() {
    let mut b = bench("tiku-rhea");
    let mut r = Rhea::new(DSP);
    let tiku_wr = |b: &mut Bench, r: &mut Rhea, off: u32, v: u32| {
        b.as_dsp(DSP)
            .wr_with(off, 2, v, |a, v, fx| rhea::tiku::write(r, a, v, fx));
    };
    tiku_wr(&mut b, &mut r, rhea::ICR, 0x0020);
    assert_eq!((r.icr(), rd(&mut b, &mut r, DSP, rhea::ISTR)), (0x0020, 0x0020));
    tiku_wr(&mut b, &mut r, rhea::ICR, 0x0000);
    assert_eq!(rd(&mut b, &mut r, DSP, rhea::ISTR), 0);
    tiku_wr(&mut b, &mut r, rhea::CMR, 0x0005);
    assert_eq!(rd(&mut b, &mut r, DSP, rhea::ISTR), 0, "only an ICR write moves ISTR");
    // the UPP's bridge: ISTR its latch
    let mut upp = Rhea::new(DSP);
    wr(&mut b, &mut upp, DSP, rhea::ICR, 0x0020);
    assert_eq!(rd(&mut b, &mut upp, DSP, rhea::ISTR), 0);
}
