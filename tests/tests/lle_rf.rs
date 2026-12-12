// SPDX-License-Identifier: MPL-2.0

//! The RF front end on the rig's builds whose row names their program's family
//! (`ngfxe_tests::builds::upp::Facts::program`), whose tunes it expects (default tier; a loud skip without the dies).
//! The machine is `Rig::lle`'s with the DR4T trace open (`ngfxe_tests::rf`), run to the family's budget (`--ignored`:
//! family A into its second band scan). It checks the node's RF front end against what the DSP's code sent, frame by
//! frame:
//!
//! - the RF die (`ngfxe_part_rf::helgo`): the MCU's boot resets it twice on GenIO 6 before the DSP's first frame, and
//!   no frame reaches it held; the die took exactly the frames the SCU sent and the FSMs' RF-bus writes; every frame in
//!   its register's length (the DSP's own table, the version's width of register 22); the version read at boot, the
//!   first frame, answered with the part's field in bits 15–12. The synthesiser's tunes: family A's search one tune,
//!   on the carrier the MCU's search list names (`F0/56`'s first ARFCN; GSM900 ARFCN 0 on the default dies) at four
//!   times its downlink; the first band scan (family B's, and family A's after its search) exactly `scan_pass`, pass
//!   after pass (the dividers at 400 kHz); family A's second `pcs_pass`, pass after pass, after whole passes of the
//!   first; the die's last divider the last frame's;
//! - the UEM's DBUS target (`ngfxe_pmic_uem::dbus`): it took exactly the frames SIO-A sent, and every read the DSP made
//!   answered the register's last written value (a file replayed from the frames), never the SIO-A latch's;
//! - the TX window: no build opens one in these runs (`CTSITTR` written only disarmed): no burst reported to the UEM,
//!   none sampled.
//!
//! It prints counts, registers, dividers and channels; no firmware byte, and no register value beyond the version
//! field and the band plans' dividers.

use ngfxe_node_upp::inspect::Insides as _;
use ngfxe_node_upp::lle::rf::RfDie;
use ngfxe_tests::rf;

use ngfxe_mdi::mdit;
use ngfxe_mdi::msg::{l1, res};
use ngfxe_mdi::transcript::Dir;
use ngfxe_part_rf::helgo::{self, Band, COMPARISON_HZ, divider, rx_hz};
use ngfxe_testkit::trial::{self, Checks, Failed, say};
use ngfxe_tests::fail;
use ngfxe_tests::read_image;
use ngfxe_tests::rig::{self, Keeping, Rig, upp};
use rf::{SCU, SIOA, run_traced, transfers};

/// Family A's budget: its search's one tune, then one whole pass of its first band scan (the 548th tune at 44.3 M on
/// 04.08, 48.0 M on 06.34).
const BUDGET_A: u64 = 50_000_000;
/// Family A's budget for the `--ignored` trial: whole passes of its second band scan (at 300 M: 1,498 and 1,373
/// PCS1900 tunes).
const BUDGET_A_LONG: u64 = 300_000_000;
/// Family B's budget: past one whole pass of its band scan (EGSM900 then DCS1800: the 548th tune at 29.3 M).
const BUDGET_B: u64 = 32_000_000;
/// One pass of the first band scan: EGSM900's 174 channels, DCS1800's 374.
const PASS: usize = 174 + 374;
/// One pass of family A's second band scan: PCS1900's 299 channels.
const PCS_PASS: usize = 299;

/// A channel's divider: the VCO at the band's multiple of the downlink, over the comparison frequency.
fn div_of(band: Band, ch: u16) -> u32 {
    (rx_hz(band, ch).unwrap() * band.vco_multiple() / COMPARISON_HZ) as u32
}

/// The dividers of one pass of the band scan, in order: EGSM900 975–1023 and 0–124 at four times the channel, then
/// DCS1800 512–885 at twice it (3GPP TS 45.005 §2; the VCO's multiples).
fn scan_pass() -> Vec<u32> {
    (975..=1023)
        .chain(0..=124)
        .map(|c| div_of(Band::Gsm900, c))
        .chain((512..=885).map(|c| div_of(Band::Dcs1800, c)))
        .collect()
}

/// The dividers of one pass of family A's second band scan: PCS1900 512–810 at twice the channel (3GPP TS 45.005 §2).
fn pcs_pass() -> Vec<u32> {
    (512..=810).map(|c| div_of(Band::Pcs1900, c)).collect()
}

/// How `tunes` follow whole passes of `first`, then, from a pass's end, `second` pass after pass: the tunes each plan
/// took, or the first that follows neither (its index, divider, the divider expected).
fn follows(tunes: &[u32], first: &[u32], second: &[u32]) -> Result<(usize, usize), (usize, u32, u32)> {
    let mut switched: Option<usize> = None;
    for (k, &t) in tunes.iter().enumerate() {
        let expect = match switched {
            Some(at) => second[(k - at) % second.len()],
            None if k % first.len() == 0 && k > 0 && !second.is_empty() && t == second[0] && t != first[0] => {
                switched = Some(k);
                second[0]
            }
            None => first[k % first.len()],
        };
        if t != expect {
            return Err((k, t, expect));
        }
    }
    Ok(match switched {
        Some(at) => (at, tunes.len() - at),
        None => (tunes.len(), 0),
    })
}

fn one_build(build: &str, long: bool, c: &mut Checks) -> Result<(), Failed> {
    let image = read_image(build)?;
    let family_a = ngfxe_tests::builds::upp::family_of(build) == Some(ngfxe_tests::builds::upp::ProgramFamily::A);
    let mut a = Rig {
        transcript: true,
        ..Rig::lle()
    }
    .machine(&image)?;
    let mut r = Keeping::default();
    let budget = match (family_a, long) {
        (true, true) => BUDGET_A_LONG,
        (true, false) => BUDGET_A,
        (false, _) => BUDGET_B,
    };
    let t = run_traced(&mut a, &mut r, budget);
    let n = upp(&mut a);
    let steps = n.fab().ctx().steps;
    let l = n.fab().devs().lle().unwrap();
    let Some(RfDie::Helgo(h)) = &l.rf.die else {
        return Err(fail("the board fits no Helgo die"));
    };
    let h = h.as_ref().clone();
    let dbus = l.rf.dbus.clone();
    // the FSMs' RF-bus writes, which the die takes beside the SCU's frames: the RX FSM's (the band and the gains a
    // receive window's program sends, `ngfxe_ip_upp::mfi::fsm`) and the TX FSM's, which the DSP starts at its RF
    // initialisation with no transmit window to follow (its program's writes before its first event)
    let fsm_rf = l.mfi.fsm.n_rf + l.mfi.fsm.n_tx_rf;
    let net = l.rf.net.clone();
    let uem_bursts = (n.fab().devs().uem().n_tx_bursts, n.fab().devs().uem().n_adc_samples);
    let mut report = String::new();
    l.rf.report(&mut report).map_err(fail)?;
    // the MCU's power-on search list (F0/56, family A): its carriers, as the HLE reads them (`on_search`: big-endian
    // ARFCNs from byte 12, 0xFFFF-ended); network parameters, never a firmware byte
    let mut bytes = Vec::new();
    let _ = n.drain_mdi_transcript(|b| bytes.extend_from_slice(b));
    let (_, script) = mdit::decode(&bytes).map_err(|e| fail(format!("{e:?}")))?;
    let search: Vec<u16> = script
        .records()
        .find(|x| {
            let e = x.as_entry();
            x.dir == Dir::M2d && e.resource() == res::GSM_DSP_CS && e.msg_id() == l1::SEARCH_LIST
        })
        .map(|x| {
            x.bytes
                .get(12..)
                .unwrap_or(&[])
                .chunks_exact(2)
                .map(|p| u16::from_be_bytes([p[0], p[1]]))
                .take_while(|&v| v != 0xFFFF)
                .collect()
        })
        .unwrap_or_default();

    // --- the RF die ---
    let frames = transfers(&t.kept, &SCU);
    let tunes: Vec<(u64, u32)> = frames
        .iter()
        .filter(|x| !x.read() && (x.addr() >> 1) & 0x1C == helgo::REG_SYNTH)
        .map(|x| (x.step, divider((u32::from((x.addr() >> 1) & 3) << 16) | x.data)))
        .collect();
    let (w, rd) = (
        frames.iter().filter(|x| !x.read()).count() as u64,
        frames.iter().filter(|x| x.read()).count() as u64,
    );
    let first = frames.first().ok_or_else(|| fail("no RF-bus frame"))?;
    say(&format!(
        "{build}: the run ended at step {steps} ({:?}); {} RF-bus frame(s), {} tune(s) (the first N {}, the last N \
         {}); {} DBUS frame(s)\n  {}",
        t.stop,
        frames.len(),
        tunes.len(),
        tunes.first().map_or(0, |x| x.1),
        tunes.last().map_or(0, |x| x.1),
        transfers(&t.kept, &SIOA).len(),
        report.trim_end().replace('\n', "\n  ")
    ));
    c.ok(
        "every frame with the start bit",
        frames.iter().all(|x| x.ar & 0x0400 != 0),
    )?;
    c.eq(
        "the die took exactly the SCU's frames and the FSMs' RF-bus writes",
        h.transfers(),
        (w + fsm_rf, rd),
    )?;
    c.eq("every frame in its register's length", h.n_width, 0)?;
    c.eq(
        "the MCU's boot reset the die twice, and no frame reached it held",
        (h.n_resets, h.n_ignored, h.in_reset),
        (2, 0, false),
    )?;
    c.eq(
        "the first frame: the version read, 16 bits",
        (first.addr(), first.bits()),
        ((helgo::REG_VERSION << 1) | 1, 16),
    )?;
    c.eq(
        "the version answered in bits 15-12",
        first.answer,
        Some(u32::from(h.version) << 12),
    )?;
    c.eq(
        "the die's last divider is the last tune's",
        h.synth_n(),
        tunes.last().map(|x| x.1),
    )?;
    let dividers: Vec<u32> = tunes.iter().map(|x| x.1).collect();
    // family A: its search's one tune, then the band scans; family B: the band scans alone
    let scans = if family_a {
        let hz = u64::from(dividers[0]) * COMPARISON_HZ / Band::Gsm900.vco_multiple();
        say(&format!(
            "{build}: the MCU's search list {search:?}; the search's tune GSM900 ARFCN {:?}",
            helgo::arfcn(Band::Gsm900, hz)
        ));
        c.eq(
            "the search's tune: the search list's first carrier (GSM900)",
            helgo::arfcn(Band::Gsm900, hz),
            search.first().copied(),
        )?;
        &dividers[1..]
    } else {
        &dividers[..]
    };
    let second = if family_a { pcs_pass() } else { Vec::new() };
    let took = follows(scans, &scan_pass(), &second);
    say(&format!(
        "{build}: the band scans' {} tune(s): {took:?} (the first scan's, the second's; else the first astray: index, \
         divider, the plan's)",
        scans.len()
    ));
    c.eq(
        "the band scans: EGSM900 975-124 x4 then DCS1800 512-885 x2, pass after pass; family A's second PCS1900 \
         512-810 x2, pass after pass, from a pass's end",
        took.is_ok(),
        true,
    )?;
    let (first, pcs) = took.unwrap_or((0, 0));
    c.ok("the first band scan: at least one whole pass", first >= PASS)?;
    if long {
        c.ok(
            "family A's first scan in whole passes, then its second: one whole PCS1900 pass at least",
            first % PASS == 0 && pcs >= PCS_PASS,
        )?;
    } else {
        c.eq("no second scan yet", pcs, 0)?;
    }

    // --- the UEM's DBUS target ---
    let dframes = transfers(&t.kept, &SIOA);
    let (dw, dr) = (
        dframes.iter().filter(|x| !x.read()).count() as u64,
        dframes.iter().filter(|x| x.read()).count() as u64,
    );
    c.eq("the target took exactly SIO-A's frames", dbus.transfers(), (dw, dr))?;
    let mut file = [0u16; 32];
    let mut misread = None;
    for x in &dframes {
        let reg = usize::from(x.addr() >> 1);
        if x.read() {
            if x.answer != Some(u32::from(file[reg])) && misread.is_none() {
                misread = Some((x.step, reg));
            }
        } else {
            file[reg] = x.data as u16;
        }
    }
    c.ok("the DSP reads DBUS", dr > 0)?;
    c.eq(
        "every DBUS read answered the register's last written value",
        misread,
        None,
    )?;
    c.eq("no frame longer than 16 bits", dbus.n_long, 0)?;

    // --- the TX window ---
    c.eq(
        "no TX window: no burst reported, none sampled",
        (net.n_tx_bursts, uem_bursts),
        (0, (0, 0)),
    )
}

fn main() {
    let mut trials = Vec::new();
    for b in rig::builds()
        .into_iter()
        .filter(|b| ngfxe_tests::builds::upp::family_of(b).is_some())
    {
        // family A's second band scan, PCS1900, 300 M steps: ignored (the default tier runs the trials unoptimised)
        let runs: &[bool] =
            if ngfxe_tests::builds::upp::family_of(b) == Some(ngfxe_tests::builds::upp::ProgramFamily::A) {
                &[false, true]
            } else {
                &[false]
            };
        for &long in runs {
            let name = if long {
                format!("lle_rf {b}: into the second band scan, PCS1900 (--ignored)")
            } else {
                format!(
                    "lle_rf {b}: the RF die and the UEM's DBUS target take the DSP's frames; the tunes follow the band \
                     plans"
                )
            };
            trials.push(trial::on_die(&name, b, long, move |c| one_build(b, long, c)));
        }
    }
    trial::run_within_jobs(trials);
}
