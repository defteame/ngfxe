// SPDX-License-Identifier: MPL-2.0

//! The GPRS rig: an attach through the DSP's own code, on a phone set to attach at power-on.
//!
//! The phone attaches at power-on only when its "GPRS connection" is "Always online"; the factory's "When needed"
//! attaches when an application asks \[C\]. The 8310 and the 3100 have the setting in their active service settings,
//! the others for the whole phone. [`aon_die`] sets it through the phone's menus on the HLE machine with no GPRS (the
//! menus are the MCU's alone \[S\]) and keeps the die in memory, never in the tree; a build whose DSP program the
//! stand-in doesn't run ([`control_dsp`]) walks them on the DSP's own code. [`machine`] runs that die on the default
//! cell with GPRS (SI 13 on TC 4, the PDCH on TS3, `ngfxe_vnet::gprs`) over the burst front end's air.

use std::collections::BTreeMap;
use std::path::PathBuf;

use ngfxe_assembly::Assembled;
use ngfxe_bts::AirConfig;
use ngfxe_emu_core::PhoneIo;
use ngfxe_emu_script::scenario::ScnStatus;
use ngfxe_node_upp::config::{DspSetup, MemoryMap};
use ngfxe_node_upp::lle::one_fabric::{DspFabricConfig, DspTiming};
use ngfxe_scenarios::defs;
use ngfxe_testkit::trial::{Failed, say};
use ngfxe_vnet::VnetCell;

use crate::rig::{self, Rig};
use crate::{fail, read_image, scn};

/// The script that sets "GPRS connection" to "Always online": the macro `gprs-aon` (`tests/scenarios/scenarios.toml`),
/// which walks the menu set's path (`to-gprs-connection`) and waits out the note and the flash write.
const AON: &str = "use gprs-aon\nend";

/// The builds the rig runs on: every tested `upp` build with GPRS whose DSP program runs on the emulated Lead3 and
/// whose menu set has a path to the setting (`AON` expands for it); the others are printed with the reason.
///
/// # Panics
///
/// When the scenarios' definitions do not read.
#[must_use]
pub fn builds() -> Vec<&'static str> {
    let d = scn::definitions().unwrap_or_else(|e| panic!("the scenarios' definitions: {e}"));
    let mut rig = Vec::new();
    let mut unscripted: BTreeMap<&str, (String, Vec<&str>)> = BTreeMap::new();
    for b in crate::builds()
        .trialled()
        .family("upp")
        .lle()
        .radio(ngfxe_desc::RadioSystem::Gprs)
    {
        match defs::expand(AON, &d.regions, b.menus, b.id) {
            Ok(_) => rig.push(b.id),
            Err(why) => unscripted
                .entry(b.menus)
                .or_insert_with(|| (why, Vec::new()))
                .1
                .push(b.id),
        }
    }
    for (set, (why, ids)) in &unscripted {
        say(&format!(
            "gprs: not run on {} -- the menu set {set} has no path to \"Always online\" \
             (tests/scenarios/menus/{set}.toml: {why})",
            ids.join(", ")
        ));
    }
    rig
}

/// `AON` expanded for `build`'s menu set: the lines the scripted user reads.
///
/// # Errors
///
/// The scenarios' definitions do not read or have no build `build`, or its menu set has no path to the setting.
pub fn aon_lines(build: &str) -> Result<Vec<String>, String> {
    scn::expanded(AON, build)
}

/// The cell: the default with GPRS (`--net gprs=1`).
#[must_use]
pub fn cell() -> VnetCell {
    VnetCell {
        gprs: true,
        ..VnetCell::default()
    }
}

/// The DSP the menus are walked on and the attach's control runs: the stand-in, but the DSP's own code on a build of the
/// later DSP generation, whose MDI layout the stand-in refuses (`TestBuild::first_dsp_generation`).
#[must_use]
pub fn control_dsp(build: &str) -> DspSetup {
    match crate::builds().get(build) {
        Some(b) if !b.first_dsp_generation() => DspSetup::Lle,
        _ => DspSetup::Hle,
    }
}

/// The memory map of a machine on `dsp`: the HLE on the one fabric, a map no command line builds (the pinned die was
/// made on it); `None`, the map the DSP program asks for, under its own code.
fn map_of(dsp: &DspSetup) -> Option<MemoryMap> {
    (!dsp.runs_own_code()).then(|| MemoryMap::OneFabric(DspFabricConfig::default()))
}

/// `build`'s machine of [`control_dsp`] with the scripted user's poll on, the default cell, the strict watchdog, the
/// built-in landmark set.
fn menus_machine(build: &str, image: &[u8]) -> Result<Box<Assembled>, Failed> {
    let dsp = control_dsp(build);
    Ok(Rig {
        memory: map_of(&dsp),
        dsp,
        landmarks: true,
        scenario: true,
        ..Rig::plain()
    }
    .machine(image)?)
}

/// `build`'s die with "GPRS connection" set to "Always online" through the phone's menus, and the scripted user's
/// lines.
pub fn aon_die(build: &str) -> Result<(Vec<u8>, Vec<String>), Failed> {
    let lines = aon_lines(build).map_err(fail)?;
    let image = read_image(build)?;
    let mut a = menus_machine(build, &image)?;
    let ran = scn::run_script(&mut a, &lines, 3_000_000_000, false)?;
    if ran.status != ScnStatus::Pass || !ran.resets.is_empty() {
        return Err(fail(format!(
            "{build}: the menus' path did not pass ({:?}, {:?}, resets {:?}): {}",
            ran.status,
            ran.stop,
            ran.resets,
            ran.lines.join(" | ")
        )));
    }
    let die = a
        .machine
        .step_node()
        .medium(0)
        .and_then(|m| m.to_vec().ok())
        .unwrap_or_default();
    Ok((die, ran.lines))
}

/// `ngfxe run --dsp <dsp> --wdt-permissive --net gprs=1` on `die`: the MCU's unmodified boot, the built-in landmark
/// set, `timing` in LLE mode and the MDI transcript recorded.
pub fn machine(die: &[u8], dsp: DspSetup, timing: DspTiming, air: AirConfig) -> Result<Box<Assembled>, Failed> {
    let lle = dsp.runs_own_code();
    Ok(Rig {
        memory: map_of(&dsp),
        net: Some(cell()),
        air,
        timing: lle.then_some(timing),
        transcript: true,
        ..Rig::of(dsp)
    }
    .machine(die)?)
}

/// `NGFXE_GPRS_SCRATCH`: a directory outside the tree where experiments keep the attach-ready die ([`aon_cached`]);
/// unset or empty, none.
pub fn scratch() -> Option<PathBuf> {
    std::env::var_os("NGFXE_GPRS_SCRATCH")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
}

/// The die set to attach: read from the scratch directory, else made (and kept there when it is set).
pub fn aon_cached(build: &str) -> Result<Vec<u8>, Failed> {
    if let Some(d) = scratch() {
        let p = d.join(format!("aon-{build}.nor"));
        if let Ok(b) = std::fs::read(&p) {
            return Ok(b);
        }
        let (die, _) = aon_die(build)?;
        let _ = std::fs::create_dir_all(&d);
        std::fs::write(&p, &die).map_err(fail)?;
        return Ok(die);
    }
    Ok(aon_die(build)?.0)
}

// --- a pair whose halves both write CARRY (the delta register's L3-PAIR-STATUS) ------------------------------------

/// The pair-status tripwire on `a`'s DSP core: its first site and count, `None` before any and in HLE mode. Family B's
/// L1 on a PDCH runs `SFTL AC0, #1 || SFTL AR1, #-1` (RM-37 03.10 `0x84D64F`, the same on 04.10–04.40), whose halves
/// both write CARRY in the execute phase, which SPRU374G §2.2 leaves undefined. The core takes the second half's value
/// and counts it (the delta register's `L3-PAIR-STATUS` \[S\]).
pub fn pair_status(a: &mut Assembled) -> Option<(u32, u64)> {
    use ngfxe_cpu_c55x::Trip;
    let t = rig::upp(a).lle_mut()?.agent.core().tripwires();
    let n = t.count(Trip::PairStatus);
    (n != 0).then(|| (t.first_pc[Trip::PairStatus as usize], n))
}
