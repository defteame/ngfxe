// SPDX-License-Identifier: MPL-2.0

//! The build: the image, the board, `--keys`, the late options judged, the machine assembled.

use super::*;

/// Assembles the machine on the media the image's opener laid, from the request the session's options make (each late
/// option as judged). Kept out of line so [`build()`]'s stack frame stays under the stack-size lint's 16 KiB.
#[inline(never)]
fn machine(
    o: &SessionOptions,
    inputs: &SessionInputs,
    l: &Late,
    dsp: DspSetup,
    image: &mut Opened,
    handset: Handset,
    shots: bool,
) -> Result<Box<Assembled>, AssemblyError> {
    let scenario_given = o.scripts.scenario.is_some();
    let die = image.media.media.first().map(|m| &*m.bytes);
    let asks = session_asks(o, &image.resolution.resolved, die);
    let listed = listed_flash(image.resolution.resolved.node, die.unwrap_or_default());
    let mut req = image.request();
    let step = image.resolution.resolved.node;
    let line = step.silicon.soc;
    let ready = ready_from_start(&image.resolution.resolved);
    let mut options = upp_options(o, l, inputs, dsp, (asks, listed));
    for b in &mut req.beside {
        let n = image.resolution.resolved.board.node(&b.id);
        if let Some(knobs) = n.and_then(|n| NodeKnobs::beside(n.silicon.soc, &options.run, &options.camera, ready)) {
            b.knobs = knobs;
        }
    }
    // what the camera sees is for the node that has it: a step node without one would refuse a picture
    if !ngfxe_catalogue::card::node_has_camera(step) {
        options.camera = CameraChoice::None;
    }
    req.knobs = NodeKnobs::of_line(line, options);
    req.world = world_options(o, handset, image.resolution.resolved.sync_off().is_some());
    req.accel = Accel::new(inputs.spawn.clone())
        .with_core(inputs.core.clone())
        .with_line(inputs.line.clone());
    req.power_hold = o.machine.power_hold;
    req.cadences = Cadences {
        links: o.links.fbus_tcp.is_some() || o.links.ir_tcp.is_some(),
        scenario: scenario_given,
        window: o.run.interactive,
        fbus_script: o.links.fbus_script.is_some(),
        shot_every: o.outputs.shot_every,
        shots,
    };
    req.die_hash =
        o.snapshots.restore.is_some() || o.snapshots.out.is_some() || o.snapshots.rewind.is_some() || o.run.interactive;
    req.trace = o.instruments.trace.is_some();
    req.expect_flash_sha256 = o.media.expect_sha256.as_deref();
    if scenario_given {
        req.extras = alloc::vec![SCENARIO_SECTION];
    }
    assemble(req).map(Box::new)
}

/// The image, the board, `--keys`, the late options judged, the machine assembled; with `app`, a new phone may
/// have the clock its first start left ([`clock_left`]).
#[inline(never)]
pub(super) fn build<'o>(
    o: &'o SessionOptions,
    inputs: &mut SessionInputs,
    app: bool,
) -> Result<Box<Built<'o>>, OpenError> {
    let mut h = Header {
        quiet: o.outputs.quiet,
        lines: Vec::new(),
        flushes: Vec::new(),
    };
    // --- --dsp: a mode this build does not run, refused before anything is read; the slot decided once ------------
    let dsp = match dsp_setup(&o.machine.dsp, inputs.dsp_script.as_deref()) {
        Ok(d) => d,
        Err(why) => return Err(h.refuse(OpenStage::Dsp, ExitKind::Usage, why)),
    };
    // --- the image, which machine ---------------------------------------------------------
    let Some(src) = o.media.image.as_ref() else {
        return Err(h.refuse(OpenStage::Image, ExitKind::Usage, "--firmware or --flash is required"));
    };
    let spec = image_spec(src, o, inputs);
    let platform = platform(&spec);
    let res = match resolve(&spec, o.board.id.as_deref()) {
        Ok(r) => r,
        Err(e) => return Err(h.refuse_after(e)),
    };
    for n in &res.notes {
        h.note(n.clone());
    }
    let pad = res.keypad();
    // --- --keys, against the board's keypad --------------------------------------------------------------------------
    let script_keys = match &o.scripts.keys {
        Some(k) => match spec::keys(k, pad.unwrap_or(&ngfxe_desc::Keypad::NONE)) {
            Ok(v) => v,
            Err(e) => return Err(h.refuse_with(e)),
        },
        None => Vec::new(),
    };
    // --- --fit, against the board's connectors ------------------------------------------------
    let fits = match fit(&o.board.fitted, res.resolved.board, res.resolved.build) {
        Ok(f) => f,
        Err(why) => return Err(h.refuse(OpenStage::Board, ExitKind::Usage, why)),
    };
    let cover = fits.cover;
    // --- the late options, judged now, refused at their points -------------------------------------------------------
    // --- --cover-suite, against the cover and the build's content caps -----------------------------------------------
    let suite = match (&inputs.cover_suite, cover.is_some()) {
        (None, _) => None,
        (Some(_), false) => {
            return Err(h.refuse(
                OpenStage::Board,
                ExitKind::Usage,
                String::from("--cover-suite: no cover is fitted to hold it (--fit cover=fun-shell)"),
            ));
        }
        (Some(f), true) => match cover_suite(res.resolved.build, f) {
            Ok(s) => Some(s),
            Err(why) => return Err(h.refuse(OpenStage::Board, ExitKind::Usage, why)),
        },
    };
    let mut l = Box::new(late(o, inputs, res.card.board_id, res.card.camera, res.card.battery));
    l.cover = cover;
    l.cover_suite = suite;
    l.accessory = fits.accessory;
    l.clock = clock_left(&res.resolved, o, inputs).filter(|_| app);
    let fbus_script = o.links.fbus_script.as_ref();
    // screenshots need a panel and a path; `--shot-every` starts the saved countdown either way
    let shots = o.outputs.screenshot.is_some() && !res.card.panels.is_empty();
    let machine_lines = res.machine_lines();
    // --- the die, the image's format, the landmarks ----------------------------------------------------------------
    let signatures = dct4::Signatures {
        file: match &inputs.signatures {
            Some(Ok(t)) => Some(t.as_str()),
            _ => None,
        },
        builtin: inputs.builtin_signatures && inputs.signatures.is_none(),
    };
    let mut image = match lay(platform, res, &spec, signatures) {
        Ok(i) => Box::new(i),
        Err(e) => return Err(h.refuse_after(e)),
    };
    if let Some(Err(e)) = &inputs.signatures {
        image.landmarks = LandmarkSource::Unavailable(format!("{}: {}", e.why, e.path));
    }
    // --- the board's other media: each given beside the image, or erased as asked, with its line; else refused -------
    let laid = match media::lay_others(o, inputs, &mut image) {
        Ok(l) => l,
        Err(e) => return Err(h.refuse_after(e)),
    };
    let mut opened = image.lines.clone();
    opened.extend(machine_lines);
    // --- the machine -----------------------------------------------------------------------------------------------
    let flash = image.media.media.first().map(|m| &*m.bytes);
    let handset = handset(&image.resolution.resolved, flash);
    let mut a = match machine(o, inputs, &l, dsp, &mut image, handset, shots) {
        Ok(a) => a,
        Err(e) => return Err(h.refuse_with(assembly_error(&e))),
    };
    // --- the PMM on the attached NOR -------------------------------------------------------
    let pmm_line = match image.pmm_on_die(&a) {
        Ok(p) => p,
        Err(e) => return Err(h.refuse_after(e)),
    };
    // the options identity over the raw spellings, the DSP mode folded in, replaces the assembly's hash (which a
    // machine built without a session keeps; this request carries no spellings, and a TIKU machine has no hash of its
    // own); then the identity list a version-3 snapshot carries
    a.id.options = options_identity(o, &identity_facts(&a));
    let list = identity_list(&a.id, &o.machine.dsp, a.behaviour());
    a.machine.set_identity(list);
    let ident = image.resolution.ident.as_ref().ok().cloned();
    Ok(Box::new(Built {
        assembled: a,
        h,
        opened,
        laid,
        pmm_line,
        ident,
        handset,
        l,
        pad,
        script_keys,
        fbus_script,
    }))
}
