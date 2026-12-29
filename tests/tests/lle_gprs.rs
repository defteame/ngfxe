// SPDX-License-Identifier: MPL-2.0

//! GPRS through the DSP's own code (long tier, `--ignored`, up to 760 M steps a run; a loud skip without the dies).
//!
//! The machine is `ngfxe_tests::gprs`'s: the die set through the phone's menus to attach at power-on ("GPRS
//! connection" → "Always online"), run with `--dsp lle --wdt-permissive --net gprs=1` at LLE mode's own timing, the MDI
//! transcript recorded. The cell carries GPRS (`ngfxe_vnet::gprs`: SI 13 on TC 4, the PDCH on TS3), and its burst front
//! end (`ngfxe-bts`) carries the PDCH's CS-1 blocks both ways. The same die in HLE mode is the control; on a build whose
//! DSP program the stand-in doesn't run (`gprs::control_dsp`: the 3220's, the 5140's and the 6020's) the LLE run is its
//! own, read against the factory's die, which doesn't attach, at the same step.
//!
//! The rungs, one checkpoint each:
//!
//! 1. the setting: the menus' path passes and the die keeps "Always online";
//! 2. the control: it attaches on that die (the SGSN counts ATTACH REQUEST and ATTACH COMPLETE), and the region of its
//!    idle screen's status line that changes is the GPRS indicator's;
//! 3. the packet access: the MCU's `IDLE_RA` with a one-phase PACKET CHANNEL REQUEST (`01111xxx`, 44.018 §9.1.8), the
//!    access burst's RA heard by the network, the DSP's `RA_INFO`, the IMMEDIATE ASSIGNMENT for that burst
//!    (`packet_ia`) reaching the MCU intact on the CCCH, and the MCU's `CHANNEL_CONFIGURE` of the PDCH (type `0x23`,
//!    the cell's PDCH timeslot, block type `0x91`, CS-1);
//! 4. `DSP_GPRS`: the DSP asks the RLC for blocks (`DSP_GPRS_DATA_SENT_STATUS`, `0xFD`/`0x81`, Eb once a block has
//!    gone), the MCU hands them (`DSP_GPRS_SEND_BLOCK`, `0x01`, block type `0x91`), the DSP notes the downlink TBF
//!    (`DSP_GPRS_DL_CONF_CHANGE_NOTE`, `0x82`) and hands the downlink data blocks to the RLC
//!    (`DSP_GPRS_RECEIVED_BLOCK`, `0x80`); PH's control blocks go the other way (`RECEIVED_BLOCK` and `SEND_BLOCK` of
//!    block type `0x91` on layer 1's resource);
//! 5. the PDCH up: every uplink block the network decodes on the PDCH is exactly a block the MCU handed the DSP, none
//!    fails its check, every burst at timing 0 to within a sample or where the build's row says (`burst_timing`,
//!    `pdch_timing`); a data block only after a downlink block with the TBF's USF, a polled answer in its RRBP block;
//! 6. the PDCH down: every PDCH block the DSP posts (PH's control blocks and the RLC's data blocks) is the network's
//!    block of that radio block, the frame number its last burst's;
//! 7. the attach: the SGSN's ATTACH REQUEST, ATTACH ACCEPT and ATTACH COMPLETE (GMM attached, the P-TMSI's TLLI), the
//!    contention resolved (the PACKET UPLINK ACK/NACK with the TLLI), the polls answered (PACKET CONTROL
//!    ACKNOWLEDGEMENT, PACKET DOWNLINK ACK/NACK), both TBFs ended;
//! 8. the "G": the idle screen's indicator region as the control's once attached.
//!
//! The other trials: the coding schemes CS-2 to CS-4 (`attach_cs`), and the menus' path, which needs no die and is not
//! ignored (`the_menus_path_is_the_recorded_one`).
//!
//! The trials print counts, steps and the virtual network's blocks and fields; screens are compared in memory, never
//! kept.

use ngfxe_node_upp::inspect::Insides as _;
use ngfxe_tests::gprs;

use std::collections::{BTreeMap, BTreeSet};

use ngfxe_bts::AirConfig;
use ngfxe_bytes::endian::be_u24;
use ngfxe_emu_machine::RunStop;
use ngfxe_mdi::mdit;
use ngfxe_mdi::msg::{self, l1, lc, res};
use ngfxe_mdi::transcript::{Dir, Record};
use ngfxe_node_upp::config::DspSetup;
use ngfxe_node_upp::lle::one_fabric::DspTiming;
use ngfxe_testkit::trial::{self, Checks, Failed, say};
use ngfxe_tests::builds::upp::ProgramFamily;
use ngfxe_tests::fail;
use ngfxe_tests::rig::{Keeping, upp};
use ngfxe_vnet::{Cs, L2Block, PdchBlock, UmChan};

/// The uplink TBF's USF the network assigns (`ngfxe_vnet::gprs`'s \[S\]).
const TBF_USF: u8 = 5;
/// One uplink sample, τ (64 a bit period, four samples a symbol).
const SAMPLE_TAU: i32 = 16;
/// RRBP 0's distance from the polling downlink block to the uplink block of the answer, frames (44.060 table
/// 10.4.5.1).
const RRBP0_FRAMES: u32 = 13;
/// A frame of the step clock.
const FRAME: u64 = 120_000;
/// How far a run may go: past every build's ATTACH COMPLETE (in LLE mode family A's at ~303 M steps, family B's at
/// ~560 M, after its first packet access at ~541 M).
const BUDGET: u64 = 760_000_000;
/// Steps a run goes on after the SGSN counted ATTACH COMPLETE, for the idle screen's indicator.
const AFTER: u64 = 60_000_000;
/// Runs go in chunks shorter than a PDCH radio block (four frames), so every block on the air is seen.
const CHUNK: u64 = 400_000;

/// What a run told, by rung.
#[derive(Default, Debug)]
struct Run {
    /// The records of the MDI transcript.
    records: Vec<Record>,
    /// The PDCH's downlink blocks the network put on the air, by their first frame.
    pdch_dl: BTreeMap<u32, L2Block>,
    /// The uplink PDCH blocks the network decoded: first frame, the 23 octets.
    pdch_ul: BTreeMap<u32, L2Block>,
    /// The network's: uplink blocks that failed their check, bursts lost, the uplink bursts' timing range.
    ul_bad: u32,
    ul_lost: u32,
    timing: Option<(i32, i32)>,
    /// The same before the network's first packet assignment: the bursts off the PDCH.
    timing_before: Option<(i32, i32)>,
    /// The packet side's counts: packet accesses, assignments, PUANs, PDAs, PCAs, PDANs, uplink and downlink TBFs
    /// ended, LLC frames up and down.
    counts: [u32; 10],
    /// The SGSN: GMM attached, the ATTACH REQUEST and ATTACH COMPLETE counts, the P-TMSI, the TLLI last used.
    attached: bool,
    attach: u32,
    complete: u32,
    ptmsi: u32,
    tlli: u32,
    /// The step the SGSN first counted ATTACH COMPLETE at.
    complete_at: Option<u64>,
    /// The idle screen at the run's end (RGB888), and its size.
    lcd: Vec<u8>,
    size: (usize, usize),
    /// How the run ended, and its last step.
    stop: String,
    end: u64,
    /// The pair-status tripwire (`gprs::pair_status`): its first site and count. On family B's packet path both
    /// halves of a pair write CARRY (the delta register's `L3-PAIR-STATUS`).
    pair: Option<(u32, u64)>,
    /// The PDCH's CS-2 to CS-4 blocks, down and up, by their first frame, and the front end's counts of both.
    pdch_dl_cs: BTreeMap<u32, PdchBlock>,
    pdch_ul_cs: BTreeMap<u32, PdchBlock>,
    n_cs: (u32, u32),
}

/// One run of `die` in `dsp` mode to [`BUDGET`], or [`AFTER`] steps past ATTACH COMPLETE, read in chunks from the air
/// (LLE mode) and the SGSN; the PDCH's data blocks in `cs`.
fn run(die: &[u8], dsp: DspSetup, cs: Cs) -> Result<Run, Failed> {
    let air = AirConfig {
        cs,
        ..AirConfig::default()
    };
    let mut a = gprs::machine(die, dsp, DspTiming::UPP8M, air)?;
    let mut r = Box::new(Keeping::default());
    let mut out = Run::default();
    let mut at = 0;
    let mut end = BUDGET;
    while at < end {
        at = (at + CHUNK).min(end);
        let s = a.machine.run(&mut *r, at);
        if !matches!(s, RunStop::Reached) {
            let why = r
                .kept
                .iter()
                .rev()
                .find(|k| k.text.starts_with("lead3"))
                .map(|k| k.text.clone());
            out.stop = format!("{s:?} at {at}: {}", why.unwrap_or_default());
            break;
        }
        let n = upp(&mut a);
        let unassigned = ngfxe_tests::rig::vnet(n).gprs.n_ia == 0;
        let f = n.fab();
        if let Some(c) = f.devs().lle().and_then(|l| l.cell.as_deref()) {
            let o = c.bts.on_air(gprs::cell().pdch_tn);
            if o.what != ngfxe_bts::Carried::Nothing && o.block.chan == UmChan::Pdch {
                if o.pdch.cs == Cs::Cs1 {
                    out.pdch_dl.insert(o.block.frame, o.l2);
                } else {
                    out.pdch_dl_cs.insert(o.block.frame, o.pdch);
                }
            }
            for (b, l2) in c.bts.uplink_log() {
                if b.chan == UmChan::Pdch {
                    out.pdch_ul.insert(b.frame, *l2);
                }
            }
            for (b, blk) in c.bts.uplink_pdch_log() {
                out.pdch_ul_cs.insert(b.frame, *blk);
            }
            if unassigned {
                out.timing_before = c.bts.uplink_timing();
            }
        }
        let s = &ngfxe_tests::rig::vnet(n).gprs.sgsn;
        if out.complete_at.is_none() && s.n_attach_complete != 0 {
            out.complete_at = Some(at);
            end = (at + AFTER).min(BUDGET);
        }
    }
    out.end = at;
    if out.stop.is_empty() {
        out.stop = format!("Reached {at}");
    }
    out.pair = gprs::pair_status(&mut a);
    let n = upp(&mut a);
    let f = n.fab();
    if let Some(c) = f.devs().lle().and_then(|l| l.cell.as_deref()) {
        let st = c.bts.stats();
        (out.ul_bad, out.ul_lost) = (st.ul_bad, st.ul_lost);
        out.n_cs = (st.dl_pdch_cs, st.ul_pdch_cs);
        out.timing = c.bts.uplink_timing();
    }
    let g = &ngfxe_tests::rig::vnet(n).gprs;
    out.counts = [
        g.n_access, g.n_ia, g.n_puan, g.n_pda, g.n_pca, g.n_pdan, g.n_ul_tbf, g.n_dl_tbf, g.n_llc_ul, g.n_llc_dl,
    ];
    let s = &g.sgsn;
    out.attached = s.gmm == ngfxe_vnet::GmmState::Attached;
    (out.attach, out.complete, out.ptmsi, out.tlli) = (s.n_attach, s.n_attach_complete, s.ptmsi, s.tlli);
    let glass = a.machine.display(0).map(|(_, d)| d);
    let (w, h) = glass.map_or((0, 0), |d| {
        let (c, r) = d.size();
        (usize::from(c), usize::from(r))
    });
    out.size = (w, h);
    out.lcd = vec![0; w * h * 3];
    if let Some(d) = glass {
        let _ = d.rgb888(&mut out.lcd);
    }
    let mut bytes = Vec::new();
    let _ = upp(&mut a).drain_mdi_transcript(|b| bytes.extend_from_slice(b));
    if !bytes.is_empty() {
        let (_, t) = mdit::decode(&bytes).map_err(|e| fail(format!("{e:?}")))?;
        out.records = t.records().cloned().collect();
    }
    Ok(out)
}

/// The scheme a `DSP_GPRS` block type names past CS-1's: `0x92` CS-2, `0x93` CS-3, `0x94` CS-4.
fn scheme(ty: u8) -> Option<Cs> {
    match ty {
        0x92 => Some(Cs::Cs2),
        0x93 => Some(Cs::Cs3),
        0x94 => Some(Cs::Cs4),
        _ => None,
    }
}

/// The MDI dialogue, by rung.
#[derive(Default, Debug)]
struct Dialogue {
    /// The MCU's `IDLE_RA`s with a one-phase packet channel request: step, RA.
    packet_ra: Vec<(u64, u8)>,
    /// The DSP's `RA_INFO`s: step, RA, frame number.
    ra_info: Vec<(u64, u8, u32)>,
    /// Packet IMMEDIATE ASSIGNMENTs reaching the MCU for one of the handset's access bursts: step, RA, the PDCH's
    /// timeslot.
    ia: Vec<(u64, u8, u8)>,
    /// The MCU's configurations of a PDCH: step, timeslot, block type.
    pdch_cfg: Vec<(u64, u8, u8)>,
    /// `DSP_GPRS`: data-sent statuses (step, with Eb), the MCU's blocks (step, 23 octets), downlink notes (step),
    /// downlink data blocks (step, frame number, 23 octets), other ids the DSP posted on it.
    sent_status: Vec<(u64, bool)>,
    rlc_blocks: Vec<(u64, L2Block)>,
    notes: Vec<u64>,
    rlc_down: Vec<(u64, u32, L2Block)>,
    other_ids: BTreeSet<u8>,
    /// PH's PDCH blocks: the control blocks posted (step, frame number, status, 23 octets) and handed down (step, 23
    /// octets).
    ph_down: Vec<(u64, u32, u8, L2Block)>,
    ph_up: Vec<(u64, L2Block)>,
    /// `DSP_GPRS` blocks of the block types past CS-1's (`0x92` CS-2 … `0x94` CS-4): the MCU's (step, type, octets)
    /// and the DSP's (step, frame number, type, status, octets).
    rlc_blocks_cs: Vec<(u64, u8, Vec<u8>)>,
    rlc_down_cs: Vec<(u64, u32, u8, u8, Vec<u8>)>,
}

/// A packet IMMEDIATE ASSIGNMENT (44.018 §9.1.18: after the L2 pseudo length, the protocol discriminator and the
/// message type `0x3F`, the page mode and "TBF" `0x1x`, the packet channel description with its timeslot in bits 2–0
/// of its first octet, and the request reference) for one of the DSP's reported access bursts: its RA and timeslot.
fn packet_ia(b: &L2Block, ra_info: &[(u64, u8, u32)]) -> Option<(u8, u8)> {
    if b[2] != 0x3F || b[3] & 0x10 == 0 {
        return None;
    }
    let ra = b[7];
    let (t1p, t3, t2) = (
        u32::from(b[8] >> 3),
        (u32::from(b[8] & 7) << 3) | u32::from(b[9] >> 5),
        u32::from(b[9] & 0x1F),
    );
    ra_info
        .iter()
        .any(|&(_, r, f)| r == ra && (f / 1326) % 32 == t1p && f % 51 == t3 && f % 26 == t2)
        .then_some((ra, b[4] & 7))
}

fn read_dialogue(records: &[Record]) -> Dialogue {
    let mut d = Dialogue::default();
    for r in records {
        let e = r.as_entry();
        let p = r.bytes.get(10..).unwrap_or(&[]);
        match (r.dir, e.resource(), e.msg_id()) {
            (Dir::M2d, res::GSM_DSP_CS, l1::IDLE_RA) if p.len() >= 3 && p[2] & 0xF8 == 0x78 => {
                d.packet_ra.push((r.at, p[2]))
            }
            (Dir::D2m, res::L1_DSP, l1::RA_INFO) if p.len() >= 4 => d.ra_info.push((r.at, p[0], be_u24(p, 1).unwrap())),
            (Dir::D2m, res::L1_DSP, l1::RECEIVED_BLOCK) if p.len() >= 33 => {
                let b: L2Block = p[10..33].try_into().unwrap();
                match p[0] {
                    lc::CCCH => {
                        if let Some((ra, tn)) = packet_ia(&b, &d.ra_info) {
                            d.ia.push((r.at, ra, tn));
                        }
                    }
                    lc::PDTCH => d.ph_down.push((r.at, be_u24(p, 3).unwrap(), p[2], b)),
                    _ => {}
                }
            }
            (Dir::M2d, res::GSM_DSP_CS, l1::CHANNEL_CONFIGURE) if p.len() >= 9 && p[7] == l1::ch::PDCH => {
                d.pdch_cfg.push((r.at, p[6], p[8]));
            }
            (Dir::M2d, res::GSM_DSP_CS, l1::SEND_BLOCK) if p.len() >= 27 && p[1] == lc::PDTCH => {
                d.ph_up.push((r.at, p[4..27].try_into().unwrap()));
            }
            (Dir::M2d, res::DSP_GPRS, msg::gprs::SEND_BLOCK) if p.len() >= 25 && p[1] == lc::PDTCH => {
                d.rlc_blocks.push((r.at, p[2..25].try_into().unwrap()));
            }
            (Dir::M2d, res::DSP_GPRS, msg::gprs::SEND_BLOCK) if p.len() >= 2 && scheme(p[1]).is_some() => {
                d.rlc_blocks_cs.push((r.at, p[1], p[2..].to_vec()));
            }
            (Dir::D2m, res::DSP_GPRS, msg::gprs::DATA_SENT_STATUS) if !p.is_empty() => {
                d.sent_status.push((r.at, p[0] & 0x10 != 0))
            }
            (Dir::D2m, res::DSP_GPRS, msg::gprs::DL_CONF_CHANGE_NOTE) => d.notes.push(r.at),
            (Dir::D2m, res::DSP_GPRS, msg::gprs::RECEIVED_BLOCK) if p.len() >= 33 && p[0] == lc::PDTCH => {
                d.rlc_down
                    .push((r.at, be_u24(p, 3).unwrap(), p[10..33].try_into().unwrap()));
            }
            (Dir::D2m, res::DSP_GPRS, msg::gprs::RECEIVED_BLOCK) if p.len() >= 10 && scheme(p[0]).is_some() => {
                d.rlc_down_cs
                    .push((r.at, be_u24(p, 3).unwrap(), p[0], p[2], p[10..].to_vec()));
            }
            (Dir::D2m, res::DSP_GPRS, id) => {
                d.other_ids.insert(id);
            }
            _ => {}
        }
    }
    d
}

/// The screen's region that differs between two frames: `(x0, y0, x1, y1)` inclusive, `None` when they are equal.
fn diff_box(a: &[u8], b: &[u8], w: usize) -> Option<(usize, usize, usize, usize)> {
    let mut bx: Option<(usize, usize, usize, usize)> = None;
    for (k, (x, y)) in a.chunks(3).zip(b.chunks(3)).enumerate() {
        if x != y {
            let (px, py) = (k % w, k / w);
            bx = Some(match bx {
                None => (px, py, px, py),
                Some((x0, y0, x1, y1)) => (x0.min(px), y0.min(py), x1.max(px), y1.max(py)),
            });
        }
    }
    bx
}

/// The pixels of region `r` of a frame `w` wide.
fn pixels(lcd: &[u8], w: usize, r: (usize, usize, usize, usize)) -> Vec<u8> {
    let mut v = Vec::new();
    for y in r.1..=r.3 {
        let at = (y * w + r.0) * 3;
        v.extend_from_slice(&lcd[at..at + (r.2 - r.0 + 1) * 3]);
    }
    v
}

/// The control's idle screen before the attach (in HLE mode a run to its first packet access; in LLE mode the factory's
/// die at the run's last step, which attaches only when an application asks) and once attached, and the region that
/// differs in the status line (the top rows): the indicator's.
struct Control {
    before: Vec<u8>,
    after: Vec<u8>,
    size: (usize, usize),
    region: Option<(usize, usize, usize, usize)>,
    run: Run,
}

fn control(build: &str, die: &[u8], dsp: &DspSetup) -> Result<Control, Failed> {
    let run = run(die, dsp.clone(), Cs::Cs1)?;
    let first = read_dialogue(&run.records).packet_ra.first().map(|x| x.0);
    let upto = first.ok_or_else(|| fail("the control made no packet access"))?;
    let factory;
    let (die, upto) = if dsp.runs_own_code() {
        factory = ngfxe_tests::read_image(build)?;
        (&factory[..], run.end)
    } else {
        (die, upto)
    };
    let mut a = gprs::machine(die, dsp.clone(), DspTiming::UPP8M, AirConfig::default())?;
    let mut r = Box::new(Keeping::default());
    let _ = a.machine.run(&mut *r, upto);
    if dsp.runs_own_code() && ngfxe_tests::rig::vnet(upp(&mut a)).gprs.sgsn.n_attach != 0 {
        return Err(fail("the factory's die attached by itself: no control"));
    }
    let (w, h) = run.size;
    let mut before = vec![0; w * h * 3];
    if let Some((_, d)) = a.machine.display(0) {
        let _ = d.rgb888(&mut before);
    }
    let top = w * 3 * (h / 8).max(1);
    let region = diff_box(&before[..top], &run.lcd[..top], w);
    Ok(Control {
        before,
        after: run.lcd.clone(),
        size: (w, h),
        region,
        run,
    })
}

fn m(s: Option<u64>) -> String {
    s.map_or_else(|| "-".to_owned(), |v| format!("{:.1} M", v as f64 / 1e6))
}

/// The rungs on `build`.
#[allow(
    clippy::large_stack_frames,
    reason = "a trial's one frame (the runs' data on the heap)"
)]
fn attach(build: &str, c: &mut Checks) -> Result<(), Failed> {
    // 1. the setting
    let (die, said) = gprs::aon_die(build)?;
    say(&format!(
        "{build}: the menus' path: {}",
        said.iter()
            .filter(|l| l.starts_with("SCN result"))
            .cloned()
            .collect::<Vec<_>>()
            .join(" | ")
    ));
    c.ok("the menus' path to \"Always online\" passes", true)?;
    // 2. the control
    let dsp = gprs::control_dsp(build);
    let ctl = control(build, &die, &dsp)?;
    let h = &ctl.run;
    let mode = if dsp.runs_own_code() { "LLE" } else { "HLE" };
    say(&format!(
        "{build} ({mode} mode, the control): ATTACH REQUEST {} COMPLETE {} at {}, attached {}; the indicator's region \
         {:?}; the run {}",
        h.attach,
        h.complete,
        m(h.complete_at),
        h.attached,
        ctl.region,
        h.stop
    ));
    c.ok(
        &format!("the control attaches ({mode} mode on the same die)"),
        h.attached && h.complete >= 1,
    )?;
    let region = ctl
        .region
        .ok_or_else(|| fail("the control's idle screen shows no indicator"))?;
    c.ok("the indicator is in the status line", region.3 < ctl.size.1 / 8)?;
    // the LLE run, or the control's own where that is one
    let own;
    let run = if dsp.runs_own_code() {
        &ctl.run
    } else {
        own = run(&die, DspSetup::Lle, Cs::Cs1)?;
        &own
    };
    let d = read_dialogue(&run.records);
    say(&format!(
        "{build} (LLE mode): packet requests {:?}; RA_INFO {:?}; packet IA {:?}; PDCH configured {:?}; the run {}",
        d.packet_ra
            .iter()
            .map(|x| format!("{} 0x{:02X}", m(Some(x.0)), x.1))
            .collect::<Vec<_>>(),
        d.ra_info
            .iter()
            .map(|x| format!("{} 0x{:02X} fn {}", m(Some(x.0)), x.1, x.2))
            .collect::<Vec<_>>(),
        d.ia.iter()
            .map(|x| format!("{} 0x{:02X} TN {}", m(Some(x.0)), x.1, x.2))
            .collect::<Vec<_>>(),
        d.pdch_cfg
            .iter()
            .map(|x| format!("{} TN {} type 0x{:02X}", m(Some(x.0)), x.1, x.2))
            .collect::<Vec<_>>(),
        run.stop
    ));
    say(&format!(
        "{build} (LLE mode): the pair-status tripwire (both halves of a pair writing one status bit, SPRU374G §2.2; L3-PAIR-STATUS): {}",
        run.pair.map_or_else(
            || "never".to_owned(),
            |(site, n)| format!("first at 0x{site:06X}, {n} time(s)")
        )
    ));
    // 3. the packet access
    let cell = gprs::cell();
    c.ok("the MCU asks for a one-phase packet access", !d.packet_ra.is_empty())?;
    let ra0 = d.packet_ra[0].1;
    c.ok(
        "the DSP's RA_INFO carries a packet channel request",
        d.ra_info.iter().any(|x| x.1 & 0xF8 == 0x78),
    )?;
    c.ok("the network counts the packet access", run.counts[0] >= 1)?;
    c.ok(
        "the packet IMMEDIATE ASSIGNMENT reaches the MCU intact on the CCCH, for the burst's RA and frame",
        !d.ia.is_empty(),
    )?;
    c.eq("the assignment's PDCH timeslot", d.ia[0].2, cell.pdch_tn)?;
    c.ok(
        &format!("the first request's RA (0x{ra0:02X}) is a one-phase request's"),
        ra0 & 0xF8 == 0x78,
    )?;
    c.ok("the MCU configures the PDCH", !d.pdch_cfg.is_empty())?;
    c.eq(
        "the PDCH's timeslot and block type (CS-1)",
        (d.pdch_cfg[0].1, d.pdch_cfg[0].2),
        (cell.pdch_tn, lc::PDTCH),
    )?;
    // 4. DSP_GPRS
    let eb = d.sent_status.iter().filter(|x| x.1).count();
    say(&format!(
        "{build} (LLE mode): DSP_GPRS: data-sent statuses {} ({eb} with Eb), the MCU's blocks {}, downlink notes {}, \
         downlink data blocks {}, other ids {:02X?}; PH's PDCH blocks down {} up {}",
        d.sent_status.len(),
        d.rlc_blocks.len(),
        d.notes.len(),
        d.rlc_down.len(),
        d.other_ids,
        d.ph_down.len(),
        d.ph_up.len()
    ));
    c.ok(
        "the DSP asks the RLC for a block when the TBF starts (DATA_SENT_STATUS)",
        !d.sent_status.is_empty(),
    )?;
    c.ok(
        "the MCU hands the DSP its RLC blocks (DSP_GPRS_SEND_BLOCK)",
        !d.rlc_blocks.is_empty(),
    )?;
    c.ok("the DSP's DATA_SENT_STATUS says blocks went (Eb)", eb >= 1)?;
    c.ok(
        "the DSP notes the downlink TBF (DL_CONF_CHANGE_NOTE)",
        !d.notes.is_empty(),
    )?;
    c.ok(
        "the DSP hands the RLC the downlink data blocks (DSP_GPRS_RECEIVED_BLOCK)",
        !d.rlc_down.is_empty(),
    )?;
    // 5. the PDCH up: every block the network decoded is one the MCU handed
    let handed: BTreeSet<L2Block> = d
        .rlc_blocks
        .iter()
        .map(|x| x.1)
        .chain(d.ph_up.iter().map(|x| x.1))
        .collect();
    let foreign: Vec<u32> = run
        .pdch_ul
        .iter()
        .filter(|(_, b)| !handed.contains(*b))
        .map(|(f, _)| *f)
        .collect();
    say(&format!(
        "{build} (LLE mode): the PDCH up: {} block(s) decoded, {} not a handed block (first frames {foreign:?}); \
         blocks failing the check {}, bursts lost {}, timing {:?}, before the PDCH {:?}",
        run.pdch_ul.len(),
        foreign.len(),
        run.ul_bad,
        run.ul_lost,
        run.timing,
        run.timing_before
    ));
    c.ok("the network decodes the DSP's PDCH blocks", !run.pdch_ul.is_empty())?;
    c.ok(
        "every uplink PDCH block the network decodes is exactly one the MCU handed",
        foreign.is_empty(),
    )?;
    c.eq("no uplink block fails its check", run.ul_bad, 0)?;
    c.eq("no uplink burst lost", run.ul_lost, 0)?;
    let facts = ngfxe_tests::builds::upp::facts(build);
    if let Some(pdch) = facts.pdch_timing {
        let first = facts.burst_timing.unwrap_or(0);
        c.eq(
            "the bursts before the PDCH at the build's own instant, the PDCH's at theirs",
            (run.timing_before, run.timing),
            (Some((first, first)), Some((first, pdch))),
        )?;
    } else {
        c.ok(
            "every burst at timing 0, to within a sample (16 τ: the receiver's resolution)",
            run.timing.is_some_and(|(lo, hi)| lo > -SAMPLE_TAU && hi < SAMPLE_TAU),
        )?;
    }
    // the USF and the polls (44.060 §10.4.1, §10.4.4–§10.4.5): a data block in the radio block after a downlink block
    // whose USF is the TBF's; a control block (a polled answer) in the block N + 13 of the downlink block N that polled
    // (S/P set, RRBP 0: the MAC header's bits 3 and 5–4)
    let (mut by_usf, mut polled, mut other) = (0, 0, Vec::new());
    for (&f, b) in &run.pdch_ul {
        let prev = run.pdch_dl.range(..f).next_back();
        let usf_ok = prev.is_some_and(|(_, dl)| dl[0] & 7 == TBF_USF);
        let poll_ok = run
            .pdch_dl
            .get(&ngfxe_gsm::tdma::fn_sub(f, RRBP0_FRAMES))
            .is_some_and(|dl| dl[0] & 0x08 != 0 && dl[0] & 0x30 == 0);
        match b[0] >> 6 {
            0 if usf_ok => by_usf += 1,
            1 if poll_ok => polled += 1,
            _ => other.push(f),
        }
    }
    say(&format!(
        "{build} (LLE mode): the uplink's grants: {by_usf} data block(s) after a downlink block with the TBF's USF, {polled} control block(s) in their poll's block (N + {RRBP0_FRAMES}); outside either: first frames {other:?}"
    ));
    c.ok(
        "every uplink data block follows a downlink block with the TBF's USF, every control block is in its poll's block",
        other.is_empty() && by_usf >= 1 && polled >= 1,
    )?;
    let data: Vec<(u32, u8, u8)> = run
        .pdch_ul
        .iter()
        .filter(|(_, b)| b[0] >> 6 == 0)
        .map(|(f, b)| (*f, (b[0] >> 2) & 0xF, b[2] >> 1))
        .collect();
    say(&format!(
        "{build} (LLE mode): the uplink's data blocks (first frame, countdown, block number): {data:?}"
    ));
    // the last TBF has one block, the ATTACH COMPLETE's: a USF that comes before the network's acknowledgement has the
    // MS send it again (44.060 §9.1.3: the oldest block pending), once on the 3100's 06.31, which attaches later than
    // the others [C: the runs]
    let again = usize::from(matches!(data[..], [.., a, b] if (a.1, a.2) == (b.1, b.2)));
    // 6. the PDCH down: every block the DSP posts is the network's
    let posted: Vec<(u64, u32, L2Block)> = d
        .ph_down
        .iter()
        .map(|x| (x.0, x.1, x.3))
        .chain(d.rlc_down.iter().copied())
        .collect();
    let wrong: Vec<u32> = posted
        .iter()
        .filter(|(_, f, b)| run.pdch_dl.get(&ngfxe_gsm::tdma::fn_sub(*f, 3)) != Some(b))
        .map(|x| x.1)
        .collect();
    let bad_status = d.ph_down.iter().filter(|x| x.2 & 1 != 0).count();
    say(&format!(
        "{build} (LLE mode): the PDCH down: {} block(s) posted ({} to PH, {} to the RLC), {} not the network's (frames \
         {wrong:?}), {bad_status} marked erroneous; {} radio block(s) on the air",
        posted.len(),
        d.ph_down.len(),
        d.rlc_down.len(),
        wrong.len(),
        run.pdch_dl.len()
    ));
    c.ok("the DSP posts PDCH blocks", !posted.is_empty())?;
    c.ok(
        "every PDCH block the DSP posts is the network's block, its frame number the block's last",
        wrong.is_empty(),
    )?;
    c.eq("no PDCH block marked erroneous", bad_status, 0)?;
    // pinned as measured: the same dialogue on every build but for the last block sent again; family B's packet path
    // runs its CARRY pair six times, the 7250i's the same pair two bytes later, the 8310's and the 3100's one of their
    // own (the tripwire at the pair's second half, the row's `pair_status`: RM-37's 0x84D651, the pair at 0x84D64F; the
    // core runs the delta register's L3-PAIR-STATUS). The network's delayed release of the downlink TBF (44.060
    // §9.3.1a) keeps the ATTACH ACCEPT's TBF open 2 s, with a polled UI Dummy filler in every eighth block: hence the
    // RLC's 15 downlink blocks, PH's 129 down and 16 up (the answers to the fillers' polls) and 22 uplink blocks
    // decoded. The ATTACH COMPLETE goes on an uplink TBF the MS asks for in its PACKET DOWNLINK ACK/NACK (no TLLI: the
    // MCU's 8 blocks).
    let pinned = (
        d.sent_status.len(),
        eb,
        d.rlc_blocks.len(),
        d.notes.len(),
        d.rlc_down.len(),
        d.ph_down.len(),
        d.ph_up.len(),
        run.pdch_ul.len(),
        run.pair,
    );
    c.eq(
        "the pinned counts: DATA_SENT_STATUS (with Eb), the MCU's blocks, notes, the RLC's downlink blocks, PH's blocks down and up, the uplink blocks decoded, the pair-status tripwire (its first site, its count)",
        pinned,
        (
            9 + again,
            7 + again,
            8 + again,
            1,
            15,
            129,
            16,
            22 + again,
            facts.pair_status,
        ),
    )?;
    // 7. the attach
    say(&format!(
        "{build} (LLE mode): the network: packet accesses {}, assignments {}, PUAN {}, PDA {}, PCA {}, PDAN {}, TBFs \
         ended {} up {} down, LLC {} up {} down; the SGSN: ATTACH REQUEST {} COMPLETE {} at {}, attached {}, P-TMSI \
         {:08X}, TLLI {:08X}",
        run.counts[0],
        run.counts[1],
        run.counts[2],
        run.counts[3],
        run.counts[4],
        run.counts[5],
        run.counts[6],
        run.counts[7],
        run.counts[8],
        run.counts[9],
        run.attach,
        run.complete,
        m(run.complete_at),
        run.attached,
        run.ptmsi,
        run.tlli
    ));
    c.ok("the SGSN takes the ATTACH REQUEST", run.attach >= 1)?;
    c.ok("the contention resolved (a PACKET UPLINK ACK/NACK)", run.counts[2] >= 1)?;
    c.ok(
        "a downlink TBF assigned on the PACCH (the ATTACH ACCEPT's)",
        run.counts[3] >= 1,
    )?;
    c.ok("the ATTACH ACCEPT goes down (an LLC frame)", run.counts[9] >= 1)?;
    c.ok(
        "the polls answered (PACKET CONTROL ACKNOWLEDGEMENT, PACKET DOWNLINK ACK/NACK)",
        run.counts[4] >= 1 && run.counts[5] >= 1,
    )?;
    c.ok("the SGSN takes the ATTACH COMPLETE", run.complete >= 1)?;
    c.ok("GMM attached", run.attached)?;
    c.eq("the handset's TLLI is the P-TMSI's (local)", run.tlli, run.ptmsi)?;
    c.ok("both TBFs ended", run.counts[6] >= 1 && run.counts[7] >= 1)?;
    // 8. the "G"
    c.eq("the screen's size", run.size, ctl.size)?;
    let (w, _) = ctl.size;
    let lle = pixels(&run.lcd, w, region);
    say(&format!(
        "{build} (LLE mode): the indicator's region {region:?} as the control's once attached: {}; as before the \
         attach: {}",
        lle == pixels(&ctl.after, w, region),
        lle == pixels(&ctl.before, w, region)
    ));
    c.ok(
        "the idle screen shows the GPRS indicator (the region as the control's once attached)",
        lle == pixels(&ctl.after, w, region),
    )?;
    c.ok(
        "and not as before the attach",
        pixels(&ctl.after, w, region) != pixels(&ctl.before, w, region),
    )?;
    let _ = FRAME;
    Ok(())
}

/// The attach of [`attach`] in LLE mode with the PDCH's data blocks in `cs` (`--net cs=`; the assignments command
/// it, also for the blocks with the TLLI): the attach completes; the DSP posts the network's blocks in the scheme to
/// the RLC (`DSP_GPRS_RECEIVED_BLOCK` of the scheme's block type), octet for octet; the MCU hands its data blocks in
/// the scheme (`DSP_GPRS_SEND_BLOCK`), and every uplink block the network decodes in it is one of them, none failing
/// its check.
#[allow(clippy::large_stack_frames, reason = "the run's machine")]
fn attach_cs(build: &str, cs: Cs, c: &mut Checks) -> Result<(), Failed> {
    let die = gprs::aon_cached(build)?;
    let run = run(&die, DspSetup::Lle, cs)?;
    let d = read_dialogue(&run.records);
    let ty = 0x91 + Cs::ALL.iter().position(|&x| x == cs).unwrap_or(0) as u8;
    say(&format!(
        "{build} (LLE mode, {cs:?}): the SGSN: ATTACH REQUEST {} COMPLETE {} at {}, attached {}; the air: {} block(s) \
         down and {} up in the scheme, {} failing the check; DSP_GPRS: the DSP's blocks {:?}, the MCU's {:?}; the run {}",
        run.attach,
        run.complete,
        m(run.complete_at),
        run.attached,
        run.n_cs.0,
        run.n_cs.1,
        run.ul_bad,
        d.rlc_down_cs
            .iter()
            .map(|x| format!("{} 0x{:02X} {} octets", m(Some(x.0)), x.2, x.4.len()))
            .collect::<Vec<_>>(),
        d.rlc_blocks_cs
            .iter()
            .map(|x| format!("{} 0x{:02X} {} octets", m(Some(x.0)), x.1, x.2.len()))
            .collect::<Vec<_>>(),
        run.stop
    ));
    c.ok(
        "the attach completes (ATTACH REQUEST, COMPLETE, GMM attached)",
        run.attach >= 1 && run.complete >= 1 && run.attached,
    )?;
    c.ok("the network sends data blocks in the scheme", run.n_cs.0 >= 1)?;
    c.ok(
        "the DSP posts data blocks in the scheme to the RLC, of the scheme's block type",
        !d.rlc_down_cs.is_empty() && d.rlc_down_cs.iter().all(|x| x.2 == ty),
    )?;
    // the frame number is the radio block's last burst's (3 frames on)
    let n = cs.octets();
    let wrong: Vec<u32> = d
        .rlc_down_cs
        .iter()
        .filter(|x| {
            let first = ngfxe_gsm::tdma::fn_sub(x.1, 3);
            run.pdch_dl_cs
                .get(&first)
                .is_none_or(|b| x.4.len() < n || x.4[..n] != *b.as_slice())
        })
        .map(|x| x.1)
        .collect();
    c.eq(
        "every block in the scheme the DSP posts is the network's, octet for octet",
        wrong,
        Vec::<u32>::new(),
    )?;
    c.eq(
        "none marked erroneous",
        d.rlc_down_cs.iter().filter(|x| x.3 & 1 != 0).count(),
        0,
    )?;
    c.ok(
        "the MCU hands data blocks in the scheme",
        !d.rlc_blocks_cs.is_empty() && d.rlc_blocks_cs.iter().all(|x| x.1 == ty),
    )?;
    c.ok("the network decodes uplink blocks in the scheme", run.n_cs.1 >= 1)?;
    let foreign: Vec<u32> = run
        .pdch_ul_cs
        .iter()
        .filter(|(_, b)| {
            !d.rlc_blocks_cs
                .iter()
                .any(|x| x.2.len() >= n && x.2[..cs.bits() / 8] == b.as_slice()[..cs.bits() / 8])
        })
        .map(|(f, _)| *f)
        .collect();
    c.eq(
        "every uplink block in the scheme the network decodes is one the MCU handed",
        foreign,
        Vec::<u32>::new(),
    )?;
    c.eq("no uplink block fails its check", run.ul_bad, 0)
}

/// The CS trials: CS-2 on family A's first build (04.08), CS-3 on family B's (03.10), CS-4 on every build of `rig`.
fn cs_trials(rig: &[&'static str]) -> Vec<(&'static str, Cs)> {
    let first = |p: ProgramFamily| {
        ngfxe_tests::builds()
            .trialled()
            .upp_where(|f| f.program == Some(p))
            .first_per_program()
            .ids()
            .into_iter()
            .filter(|b| rig.contains(b))
    };
    first(ProgramFamily::A)
        .map(|b| (b, Cs::Cs2))
        .chain(first(ProgramFamily::B).map(|b| (b, Cs::Cs3)))
        .chain(rig.iter().map(|b| (*b, Cs::Cs4)))
        .collect()
}

/// The menus' path to "Always online" (`gprs::aon_lines`, the macro `gprs-aon` of `tests/scenarios/`), the scripted
/// user's input for the die every rung starts from, is the recorded one on each build of the rig: its menu set's line
/// count and digest (`sha16` of the lines joined).
fn the_menus_path_is_the_recorded_one(rig: &[&'static str]) -> Result<(), Failed> {
    const RECORDED: [(&str, usize, &str); 7] = [
        ("nhm7", 34, "e9d63e24b558a65e"),
        ("npl5", 29, "3c5d4225426d9e37"),
        ("rh19", 38, "5dc0c211dcd4224f"),
        ("rh20", 29, "772b5cfaf568ed66"),
        ("rh37", 31, "495d6edeb5685819"),
        ("rm30", 32, "e2c8213d697ed922"),
        ("rm37", 30, "4c61876410b74075"),
    ];
    let mut c = Checks::new("the menus' path");
    c.eq(
        "the rig's builds",
        rig.to_vec(),
        vec![
            "nhl4jx-v0541",
            "nhm7-v0620",
            "npl5-v0317",
            "rh19-v0631",
            "rh19-v0310",
            "rh20-0408",
            "rh20-0634",
            "rh37-v0622",
            "rm30-v0522",
            "rm30-v0352",
            "rm37-0310",
            "rm37-0410",
            "rm37-0420",
            "rm37-0440",
        ],
    )?;
    for build in rig {
        let menus = ngfxe_tests::builds().get(build).map_or("", |b| b.menus);
        let lines = gprs::aon_lines(build).map_err(fail)?;
        let got = (lines.len(), ngfxe_tests::sha16(lines.join("\n").as_bytes()));
        let want = RECORDED
            .iter()
            .find(|(set, ..)| *set == menus)
            .map(|(_, n, sha)| (*n, String::from(*sha)));
        c.eq(&format!("{build}'s path ({menus}'s)"), Some(got), want)?;
    }
    c.finish()
}

fn main() {
    let rig = gprs::builds();
    let mut trials = Vec::new();
    let recorded = rig.clone();
    trials.push(trial::Trial::test(
        "lle_gprs: the menus' path to \"Always online\" is the recorded one on each build of the rig",
        move || the_menus_path_is_the_recorded_one(&recorded),
    ));
    for &build in &rig {
        let name = format!(
            "lle_gprs {build}: the GPRS attach through the DSP's own code -- the packet access, DSP_GPRS, the PDCH both \
             ways, ATTACH ACCEPT and COMPLETE, the \"G\" (--ignored)"
        );
        trials.push(trial::on_die(&name, build, true, move |c| attach(build, c)));
    }
    for (build, cs) in cs_trials(&rig) {
        let name = format!(
            "lle_gprs {build} {cs:?}: the attach with the PDCH's data blocks in {cs:?} both ways through the DSP's own \
             code (--ignored)"
        );
        trials.push(trial::on_die(&name, build, true, move |c| attach_cs(build, cs, c)));
    }
    trial::run_within_jobs(trials);
}
