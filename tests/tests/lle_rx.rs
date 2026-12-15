// SPDX-License-Identifier: MPL-2.0

//! The MFI's receive path in the machine on the tested builds' dies (a firmware trial of the `default` tier; a loud
//! skip without the dies). Past the device sync, the DSP's L1 opens its first RX windows (family A's
//! frequency-correction search, family B's band scan) and the MFI paces the noise floor's samples to v2, the core
//! running v2's discard path and its soft-dual packet. From before the first window opens to 300 K steps (≈ 390
//! blocks) past it, the trial holds:
//!
//! - the pace: every word of every block the MFI completed is read by the DSP, still queued, or, on a board whose RF die
//!   names a receive delay (the 3100's), dropped with a window's close while on the delay line or still on it
//!   (`ngfxe_node_upp::lle::air::RxDelay`); none dropped by the FIFO, no read of an empty FIFO, no stop;
//! - the plain batches and sleep skips byte-identical to the general-only step at the stretch's end;
//! - two runs byte-identical there;
//! - the full audit (each skip checked against the work it replaces) with no finding over the first window's opening.
//!
//! It prints only counts and steps; the die's bytes are read at run time, never kept.

use ngfxe_assembly::Assembled;
use ngfxe_emu_machine::Audit;
use ngfxe_ip_upp::mfi::BLOCK_WORDS;
use ngfxe_node_upp::inspect::Insides as _;
use ngfxe_testkit::trial::{self, Checks, Failed, say};
use ngfxe_tests::fail;
use ngfxe_tests::read_image;
use ngfxe_tests::rig::{self, Keeping, Rig, upp};

/// The step by which the first window must open: past the first DSP generation's (11.6 M steps on family B, 13.8 M on
/// 04.08, 17.5 M on 06.34: the lab's `receive`) and 06.22's, whose MCU releases its DSP later (39.8 M \[C:run\]).
const WINDOW_BY: u64 = 80_000_000;
/// The stride of the search for the window's opening.
const STRIDE: u64 = 50_000;
/// The stretch past the first window's opening.
const STRETCH: u64 = 300_000;
/// The audited stretch: from this far before the opening ...
const AUDIT_BEFORE: u64 = 20_000;
/// ... to this far after it (≈ 39 blocks).
const AUDIT_AFTER: u64 = 30_000;

/// `ngfxe run --dsp lle --net off --wdt-permissive --mdi-transcript FILE` on the die.
fn machine(image: &[u8]) -> Result<Box<Assembled>, Failed> {
    Ok(Rig {
        transcript: true,
        ..Rig::lle()
    }
    .machine(image)?)
}

fn windows(a: &mut Assembled) -> u64 {
    upp(a).fab().devs().lle().unwrap().mfi.rx.windows
}

fn one_build(build: &str, c: &mut Checks) -> Result<(), Failed> {
    let image = read_image(build)?;
    // --- the first window, and the stretch past it ------------------------------------------------------------------
    let mut a = machine(&image)?;
    let mut r = Keeping::default();
    let mut at = 0;
    while windows(&mut a) == 0 {
        at += STRIDE;
        if at > WINDOW_BY {
            return Err(fail("no RX window opened"));
        }
        let s = a.machine.run(&mut r, at);
        c.eq("the run goes on", format!("{s:?}"), "Reached".to_owned())?;
    }
    let open = upp(&mut a).fab().devs().lle().unwrap().mfi.rx.start;
    let end = open + STRETCH;
    let s = a.machine.run(&mut r, end);
    c.eq("the stretch runs through", format!("{s:?}"), "Reached".to_owned())?;
    let (mx, stop, dropped, on_line) = {
        let n = upp(&mut a);
        let devs = n.fab().devs().lle().unwrap();
        let (dropped, on_line) = devs
            .rx_delay
            .as_deref()
            .map_or((0, 0), |d| (d.n_dropped, u64::from(d.n)));
        let mx = devs.mfi.rx.clone();
        (mx, n.lle().unwrap().last_stop.clone(), dropped, on_line)
    };
    let (released, ready) = rig::gate_steps(&mut a);
    let ready = ready.ok_or_else(|| fail("the rings never ready"))?;
    say(&format!(
        "{build}: the DSP released at step {}, the rings ready at step {ready}; the first RX window opened at step \
         {open} ({} step(s) on); by step {end}: {} window(s), {} block(s), {} request(s) ({} merged), {} word(s) read, \
         {} queued, {dropped} block(s) dropped with a window's close on the delay line, {on_line} on it; the discard \
         path run by the core",
        released.map_or_else(|| "-".to_owned(), |s| s.to_string()),
        open - ready,
        mx.windows,
        mx.n_blocks,
        mx.n_requests,
        mx.n_merged,
        mx.n_read,
        mx.ring.count(),
    ));
    c.eq("no stop", stop, None)?;
    c.ok("blocks paced", mx.n_blocks >= 16)?;
    c.eq("no word dropped, no empty read", (mx.n_overrun, mx.n_underrun), (0, 0))?;
    c.eq(
        "every block completed is delivered, dropped with a window's close on the delay line, or still on it",
        mx.n_requests + mx.n_merged + dropped + on_line,
        mx.n_blocks,
    )?;
    c.eq(
        "every word of every block completed is read, still queued, dropped on the delay line or still on it",
        mx.n_read + u64::from(mx.ring.count()) + BLOCK_WORDS as u64 * (dropped + on_line),
        BLOCK_WORDS as u64 * mx.n_blocks,
    )?;
    let ba = a.machine.save().map_err(fail)?;
    // --- determinism ------------------------------------------------------------------------------------------------
    let mut b = machine(&image)?;
    let mut rb = Keeping::default();
    let _ = b.machine.run(&mut rb, end);
    c.ok(
        &format!("two runs byte-identical at step {end}"),
        b.machine.save().map_err(fail)? == ba,
    )?;
    // --- the fast variants against the general step -----------------------------------------------------------------
    let mut g = machine(&image)?;
    g.machine.set_general_only(true);
    let mut rg = Keeping::default();
    let sg = g.machine.run(&mut rg, end);
    c.eq(
        "the general-only run reaches the stretch's end",
        format!("{sg:?}"),
        "Reached".to_owned(),
    )?;
    c.ok(
        &format!("the plain batches and sleep skips equal the general step at {end}"),
        g.machine.save().map_err(fail)? == ba,
    )?;
    // --- the full audit over the first window's opening -------------------------------------------------------------
    let mut u = machine(&image)?;
    let mut ru = Keeping::default();
    let _ = u.machine.run(&mut ru, open - AUDIT_BEFORE);
    u.machine.audit_mode(Audit::Full);
    let su = u.machine.run(&mut ru, open + AUDIT_AFTER);
    c.eq("the audited run finds nothing", format!("{su:?}"), "Reached".to_owned())?;
    c.ok("the audited stretch holds the window", windows(&mut u) >= 1)?;
    Ok(())
}

fn main() {
    let mut trials = Vec::new();
    for build in rig::builds() {
        let name = format!(
            "lle_rx {build}: the MFI's receive path in the machine -- its pace, the fast variants, determinism, the audit"
        );
        trials.push(trial::on_die(&name, build, false, move |c| one_build(build, c)));
    }
    trial::run_within_jobs(trials);
}
