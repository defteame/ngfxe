// SPDX-License-Identifier: MPL-2.0

//! `Shadow` over the air, the fast path over the air, the scenarios.

use ngfxe_node_upp::inspect::Insides as _;

use super::*;

/// `Shadow` over the air: the comparison machine with `--dsp shadow` (the HLE predicting beside the Lead3 from the MDI
/// tap, hearing no network) through the registration and the short message. No record falls in a class the evidence
/// map lacks, and the radio-independent classes (every class but `radio_class`'s) pair with no field mismatched, none
/// missing or outside its window. The radio classes are printed, not checked: the predictor cannot hear what the DSP
/// decodes.
pub(super) fn shadow_air(build: &str, c: &mut Checks) -> Result<(), Failed> {
    let (_, n, t) = run(
        build,
        AirConfig::default(),
        DspTiming::NONE,
        BUDGET,
        Some(SMS_AT),
        DspSetup::Shadow,
    )?;
    let t = t.ok_or_else(|| fail("no Shadow slot in a --dsp shadow machine"))?;
    say(&format!(
        "{build} (Shadow over the air, the no-wait timing):\n{}",
        t.report
    ));
    // the machine is the LLE's: it registers and takes the message
    c.ok(
        "over the air: the location update accepted, the short message delivered",
        n.lu_accept >= 1 && n.sms_mt >= 1,
    )?;
    c.ok("no record in a class the evidence map lacks", !t.unmapped)?;
    let independent: Vec<&(String, bool, [u64; 9])> = t.rows.iter().filter(|r| !r.1).collect();
    c.ok(
        "the radio-independent classes saw records (the announcement, the start-up tune's)",
        independent.len() >= 2,
    )?;
    // predicted, posted, paired, mismatched, out of the window, missing, extra
    let off: Vec<String> = independent
        .iter()
        .filter(|r| r.2[3] != 0 || r.2[4] != 0 || r.2[5] != 0 || r.2[6] != 0)
        .map(|r| format!("{}: {:?}", r.0, r.2))
        .collect();
    c.eq(
        "the radio-independent classes: every pair's fields equal, none outside its window, none missing or extra",
        off,
        Vec::<String>::new(),
    )
}

/// Where the fast variants and the audit run on `build` (steps): the snapshot, a little before the first access burst;
/// the audit's start and length, across the burst's transmit window (the DSP's `RA_INFO` at 142.4 M on family B, 154.7
/// M on 04.08); the variants' end, past the SDCCH's first uplink blocks.
fn audit_points(build: &str) -> (u64, u64, u64, u64) {
    match ngfxe_tests::builds::upp::family_of(build) {
        Some(ngfxe_tests::builds::upp::ProgramFamily::A) => (154_000_000, 154_600_000, 200_000, 162_000_000),
        Some(ngfxe_tests::builds::upp::ProgramFamily::B) => (142_000_000, 142_400_000, 200_000, 150_000_000),
        None => {
            panic!(
                "{build}: its program's family is not in its row (ngfxe-trial-builds' src/upp.rs): no points are measured"
            )
        }
    }
}

/// The fast path over the air on LLE mode's own machine (RM-37 03.10 and RH-20 04.08), from a snapshot before the
/// first access burst: the general-only step and the default (plain batches, sleep skips) byte-identical past the
/// SDCCH's first uplink blocks, and the full audit across the burst's transmit window with no finding.
pub(super) fn fast_path(build: &str, c: &mut Checks) -> Result<(), Failed> {
    let (snap_at, audit_from, audit_steps, variants_to) = audit_points(build);
    let image = read_image(build)?;
    let machine = || Rig::on_air(AirConfig::default(), DspTiming::UPP8M).machine(&image);
    let mut a = machine()?;
    let mut r = Keeping::default();
    c.ok(
        "the run reaches the snapshot",
        matches!(a.machine.run(&mut r, snap_at), RunStop::Reached),
    )?;
    let snap = a.machine.save().map_err(fail)?;
    let from = |general: bool| -> Result<Box<Assembled>, Failed> {
        let mut m = machine()?;
        m.machine.load(&snap).map_err(|e| fail(format!("{e:?}")))?;
        m.machine.set_general_only(general);
        Ok(m)
    };
    let tx_windows = |m: &mut Assembled| upp(m).fab().devs().lle().map_or(0, |l| l.mfi.tx.windows);
    let (mut g, mut f) = (from(true)?, from(false)?);
    let (mut rg, mut rf) = (Keeping::default(), Keeping::default());
    let w0 = tx_windows(&mut f);
    c.ok(
        "the general-only run reaches the variants' end",
        matches!(g.machine.run(&mut rg, variants_to), RunStop::Reached),
    )?;
    c.ok(
        "the default run reaches it",
        matches!(f.machine.run(&mut rf, variants_to), RunStop::Reached),
    )?;
    let windows = tx_windows(&mut f) - w0;
    let (bg, bf) = (g.machine.save().map_err(fail)?, f.machine.save().map_err(fail)?);
    say(&format!(
        "{build}: the fast variants from {:.1} M to {:.1} M steps: {windows} transmit window(s); the sections {}",
        snap_at as f64 / 1e6,
        variants_to as f64 / 1e6,
        if bg == bf { "byte-identical" } else { "differ" }
    ));
    c.ok(
        "the variants' stretch transmits (the access burst, the SDCCH)",
        windows >= 2,
    )?;
    c.ok("the plain batches and sleep skips equal the general step", bg == bf)?;
    let mut u = from(false)?;
    let mut ru = Keeping::default();
    c.ok(
        "the run reaches the audit's start",
        matches!(u.machine.run(&mut ru, audit_from), RunStop::Reached),
    )?;
    let w0 = tx_windows(&mut u);
    u.machine.audit_mode(Audit::Full);
    let su = u.machine.run(&mut ru, audit_from + audit_steps);
    let windows = tx_windows(&mut u) - w0;
    say(&format!(
        "{build}: the full audit over {audit_steps} steps from step {audit_from}: {windows} transmit window(s), {su:?}"
    ));
    c.ok("the audited stretch holds the access burst's window", windows >= 1)?;
    c.eq("the audited run finds nothing", format!("{su:?}"), "Reached".to_owned())
}

/// The scenario `name` (`boot-idle`, `sms-in` or `sms-out`) on `build` at `timing` (LLE mode's own, as `ngfxe
/// scenario run … --dsp lle` runs it, or the no-wait timing, which the session cannot run), by the scripted user
/// (`scn`): every checkpoint on its golden hash, every log pattern of the phase matched, no reset.
pub(super) fn scenario(build: &str, name: &str, timing: DspTiming, c: &mut Checks) -> Result<(), Failed> {
    let o = scn::run(build, name, timing)?;
    for l in &o.lines {
        if l.starts_with("SCN ok") || l.starts_with("SCN FAIL") || l.starts_with("SCN result") || l.starts_with("NET ")
        {
            say(&format!("{build} {name}: {l}"));
        }
    }
    say(&format!("{build} {name}: the run ended: {}", o.stop));
    c.eq(
        &format!("{name}: every checkpoint met on its golden hash (the scripted user's verdict)"),
        format!("{:?}", o.status),
        "Pass".to_owned(),
    )?;
    c.eq(
        "every checkpoint has a golden hash",
        o.unpinned.clone(),
        Vec::<String>::new(),
    )?;
    for (p, hit) in &o.logs {
        c.ok(&format!("the phase's log pattern {p}"), *hit)?;
    }
    c.eq("no reset", o.resets, Vec::new())
}
