// SPDX-License-Identifier: MPL-2.0

//! [`Session::open`] and its last steps: the scripts armed, the drivers built, `--snapshot-in` restored, the replay
//! log's header made.

use ngfxe_emu_machine::LoadError;
use ngfxe_emu_spec::TakenBy;

use super::*;
use crate::screen::Screen;

/// `--snapshot-in`: the machine's two-phase restore, the `restored` lines, and the FBUS script's cable and the host
/// links re-plugged. Not inlined, so [`Session::start`]'s frame stays under the stack-size lint's 16 KiB.
#[inline(never)]
fn restore_in(
    o: &SessionOptions,
    inputs: &SessionInputs,
    a: &mut Assembled,
    drv: &mut Drivers,
    h: &mut Header,
) -> Result<(), OpenError> {
    if let Some(path) = &o.snapshots.restore {
        let p = path.as_str();
        let r = match &inputs.restore {
            Some(Ok(bytes)) => {
                let mut x = ScnSection(drv.scenario.as_deref_mut());
                crate::restore::restore(o, a, bytes, p, &mut x).map_err(|r| {
                    let (LoadError::Refused(v) | LoadError::NoUndo(v) | LoadError::Broken { refused: v, .. }) = r.error;
                    // by its options alone: the settings that were others
                    let by =
                        r.by.or_else(|| crate::settings_then::settings_then(o, a, bytes).map(TakenBy::Settings));
                    (v.why, by)
                })
            }
            _ => Err((format!("cannot open {p}"), None)),
        };
        let words = match r {
            Ok(words) => words,
            Err((why, by)) => {
                let mut e = OpenError::new(
                    OpenStage::Restore,
                    ExitKind::SnapshotRefused,
                    format!("refusing snapshot: {why}"),
                );
                e.taken_by = by;
                if drv.scenario.is_none() && taken_with_scenario(inputs) {
                    e.lines.push(String::from(
                        "ngfxe: it was taken with a --scenario running: restore it under the same --scenario",
                    ));
                }
                return Err(refused(h, e));
            }
        };
        let steps = a.machine.steps();
        h.always(format!(
            "restored  {p} at step {steps}  audio-samples {} trace-records {}",
            sound_samples(a),
            trace_records(a)
        ));
        for w in words {
            h.always(format!("restored  {p}: {w}"));
        }
        if let Some(line) = drv.scenario.as_deref().and_then(Scenario::restored_line) {
            h.always(line);
        }
        if let Some(rp) = drv.replug_fbus(a.machine.nodes_mut(), steps) {
            h.always(rp.line(steps));
        }
        // the tools on --fbus-tcp and --ir-tcp are outside the phone too: whatever connects next starts afresh
        let [fbus, ir, ..] = drv.links.replug_all(a.machine.nodes_mut());
        if let Some(n) = fbus {
            h.always(format!(
                "restored  the FBUS cable (--fbus-tcp) is re-plugged at step {steps}: a snapshot carries the phone, \
                 not the tool on the port -- {n} byte(s) the phone had sent are not the next client's"
            ));
        }
        if let Some(n) = ir {
            h.always(format!(
                "restored  the infrared peer (--ir-tcp) starts afresh at step {steps}: a snapshot carries the phone, \
                 not the device across the air -- {n} byte(s) the phone had sent are not the next peer's"
            ));
        }
    }
    Ok(())
}

/// Whether the snapshot to restore carries the scenario's section: one taken with a `--scenario` running.
fn taken_with_scenario(inputs: &SessionInputs) -> bool {
    let Some(Ok(bytes)) = &inputs.restore else {
        return false;
    };
    ngfxe_emu_state::d4sn::File::parse(bytes, "").is_ok_and(|f| f.section(SCENARIO_SECTION.name.as_str()).is_some())
}

/// The speed switch that turns a node's DSP translators on and off, where a node has one (the TIKU node's).
const DSP_XLAT: &str = "dsp-xlat";

/// The switch that lets an application engine's DSP run ahead on a thread of its own
/// (`ngfxe_node_omap1::levers::TWO_CORES`); with a word behind a point it says how.
const ENGINE_AHEAD: &str = "app-two-cores";

/// The speed switch `name` as a session sets it where it is asked for `on` or off. An application engine's DSP runs on
/// the main thread, whoever asks for more: on a thread of its own it does not do the same yet since its DMA's transfers
/// take their time. Work of its DMA or its ports that falls due at the end of a run, or within the bundle it goes to
/// sleep with, can come at another time there than on the main thread. The node's own tests and measurements turn it on
/// at the node.
pub(crate) fn at_home(name: &str, on: bool) -> (&str, bool) {
    match name.strip_prefix(ENGINE_AHEAD) {
        Some(how) if how.is_empty() || how.starts_with('.') => (ENGINE_AHEAD, false),
        _ => (name, on),
    }
}

/// Sets the speed switches ([`SessionInputs::speed`]) in order on the machine's nodes, each on every node that has it,
/// through `PhoneIo::set_speed`. The first name no node has gives the refusal.
pub(crate) fn apply_speed(a: &mut Assembled, list: &[(String, bool)]) -> Result<(), String> {
    let nodes = a.machine.nodes_mut();
    for (name, on) in list {
        let mut taken = false;
        for n in &mut *nodes {
            taken |= PhoneIo::set_speed(n, name, *on);
        }
        if !taken {
            let known: Vec<&str> = nodes.iter().flat_map(PhoneIo::speed_switches).copied().collect();
            let known = known.join(", ");
            return Err(format!(
                "refusing speed switch `{name}`: the phone has no switch of that name (it has: {})",
                if known.is_empty() { "none" } else { known.as_str() }
            ));
        }
    }
    Ok(())
}

impl Session {
    /// Opens a session: builds it stage by stage, gives every header line as an event, and returns the first refusal
    /// with its line and exit.
    ///
    /// # Errors
    ///
    /// [`OpenError`]: the stage, the exit, the refusal's lines, and what was printed before it.
    pub fn open(o: SessionOptions, inputs: SessionInputs) -> Result<Session, OpenError> {
        Self::open_with_defaults(Box::new(o), inputs, false)
    }

    /// Opens a phone for the app, including the assembled nodes' application speed defaults.
    /// Explicit [`SessionInputs::speed`] settings take precedence. A phone whose clock was not kept has the one its
    /// first start in the factory left (`ngfxe_desc::FirstStartRule::clock`) where its network gives the time, as the
    /// replay's header says. An instruction the application engine's DSP does not know the effect of is left out and
    /// logged ([`Switch::DspLeavesOut`]); one in whose reserved bits a later core's manual has another is logged on the
    /// modem's DSP, which goes on ([`Switch::DspReadsOn`]). Every other opening ends the run at either. A snapshot carries
    /// none of these settings, only how often one was left out.
    ///
    /// # Errors
    ///
    /// The same refusals as [`Session::open`], including a switch the node refuses.
    pub fn open_app(o: SessionOptions, inputs: SessionInputs) -> Result<Session, OpenError> {
        Self::open_with_defaults(Box::new(o), inputs, true)
    }

    fn open_with_defaults(o: Box<SessionOptions>, mut inputs: SessionInputs, app: bool) -> Result<Session, OpenError> {
        let mut b = build(&o, &mut inputs, app)?;
        if b.l.clock.is_some() {
            inputs.rtc = Some(Ok(b.l.clock));
        }
        if app {
            for n in b.assembled.machine.nodes_mut() {
                let _ = n.set_switch(Switch::DspLeavesOut(true));
                let _ = n.set_switch(Switch::DspReadsOn(true));
            }
            // The same worker can run several kinds of phones. Only the assembled nodes supply their defaults.
            // Keep the list on the usual path through validation, initial restore and later snapshot loads.
            let nodes = b.assembled.machine.nodes().iter();
            for &name in nodes.flat_map(PhoneIo::app_speed_switches) {
                if !inputs.speed.iter().any(|(given, _)| given == name) {
                    inputs.speed.push((String::from(name), true));
                }
            }
        }
        for (name, on) in &mut inputs.speed {
            let (to, stays) = at_home(name, *on);
            (*name, *on) = (String::from(to), stays);
        }
        // what a new card holds, before a kept one is laid on it (`header`)
        let sim_made = b.assembled.machine.nodes().iter().find_map(PhoneIo::sim_card);
        let scn = header(&mut b, &o, &inputs)?;
        let (a, h, pad, keys, fbus) = (b.assembled, b.h, b.pad, b.script_keys, b.fbus_script.cloned());
        let (scene, ident, handset) = (b.l.scene.take(), b.ident.take(), b.handset);
        let given = (&inputs, b.laid.as_slice());
        let mut s = Session::start(o, given, (a, ident, handset), h, (pad, keys, fbus, scene), scn)?;
        s.sim_made = sim_made;
        Ok(s)
    }

    /// Arms the machine's scripts, builds the drivers, restores `--snapshot-in` and makes the session.
    #[inline(never)]
    fn start(
        o: Box<SessionOptions>,
        (inputs, laid): (&SessionInputs, &[media::LaidSum]),
        (mut a, ident, handset): (Box<Assembled>, Option<FwIdent>, Handset),
        mut h: Header,
        scripts: (
            Option<&'static ngfxe_desc::Keypad>,
            Vec<spec::ScriptKey>,
            Option<FbusScript>,
            Option<CameraScene>,
        ),
        scn: Option<Scenario>,
    ) -> Result<Session, OpenError> {
        let (pad, script_keys, fbus_script, scene) = scripts;
        let start = a.machine.steps();
        if let Some(pad) = pad {
            queue_script_keys(&mut a, pad, &script_keys);
        }
        for (k, p) in o.snapshots.at.iter().enumerate() {
            let ev = p.event.map(|e| e as u16 + 1);
            if a.machine.add_point(p.at, ev).is_err() {
                return Err(h.refuse(
                    OpenStage::Registry,
                    ExitKind::Internal,
                    format!("--snapshot-at: point {k} does not fit"),
                ));
            }
        }
        if o.instruments.lstrace.is_some() {
            let window = TraceStart::Window {
                from: o.instruments.lstrace_from,
                steps: o.instruments.lstrace_steps,
            };
            let _ = Inspect::start_trace(a.machine.step_node_mut(), names::CORE_TRACE, window);
        }
        let fbus = fbus_script.map(|f| Box::new((FbusDriver::new(&f, false), ScriptPc::new())));
        let mut drv = Box::new(Drivers {
            quiet: o.outputs.quiet,
            pad,
            connectors: a.resolved.board.connectors,
            build: a.resolved.build,
            node_ids: a.surface.nodes().to_vec(),
            scenario: scn.map(Box::new),
            fbus,
            events: Vec::new(),
            epoch: 0,
            keys: Keys::default(),
            end: None,
            sound: SoundKeep {
                keep: o.outputs.audio_out.is_some() || o.run.interactive,
                pcm: VecDeque::new(),
                side: VecDeque::new(),
                dropped: 0,
                sum: ngfxe_emu_core::surface::SoundSum::default(),
            },
            links: Links {
                on: LinkId::ALL.map(|l| match l {
                    LinkId::FBUS => o.links.fbus_tcp.is_some(),
                    LinkId::IR => o.links.ir_tcp.is_some(),
                    _ => false,
                }),
                at: LinkId::ALL.map(|l| a.surface.link(l.port()?).map(|l| (l.node, l.port))),
                input: Default::default(),
                pumps: 0,
            },
            ring: None,
            speed_every: o.instruments.speed_every,
            speed_next: start.saturating_add(o.instruments.speed_every),
        });
        // --- --snapshot-in -------------------------------------------------------------------------------------------
        restore_in(&o, inputs, &mut a, &mut drv, &mut h)?;
        // --- translators an earlier session gave up, in place of the machine's own (not state) -------------------------
        crate::xlat::carry_in(&mut a, inputs, &mut |l| h.always(l));
        // --- the nodes' speed switches, the machine built and restored -----------------------------------------------
        if let Err(why) = apply_speed(&mut a, &inputs.speed) {
            return Err(h.refuse(OpenStage::Build, ExitKind::Usage, why));
        }
        // the DSP's code interpreted alone (`SessionInputs::dsp_interpret`) where the node's DSP translators are a speed
        // switch of their own (the TIKU node's `dsp-xlat`; the UPP node takes it in its options)
        if inputs.dsp_interpret {
            let node = a.machine.step_node_mut();
            if PhoneIo::speed_switches(node).contains(&DSP_XLAT) {
                let _ = PhoneIo::set_speed(node, DSP_XLAT, false);
            }
        }
        // --- --rewind: the ring, starting with the machine as the run starts -----------------------------------------
        if let Some(r) = o.snapshots.rewind {
            let mut rw = match Rewind::new(a.id, r.slots) {
                Ok(rw) => Box::new(rw),
                Err(_) => {
                    return Err(h.refuse(OpenStage::Rewind, ExitKind::Internal, "--rewind: out of memory"));
                }
            };
            rw.set_version(a.machine.d4sn_version());
            let steps = a.machine.steps();
            rw.set_interval(r.every, steps);
            let tick = a.machine.tick();
            let saved = {
                let mut x = ScnSection(drv.scenario.as_deref_mut());
                let asked = a.machine.measure(&mut x);
                asked.and_then(|_| a.machine.save_packed(&mut x, rw.take_buffer()))
            };
            match saved {
                Ok(buf) => rw.push(buf, steps, tick),
                Err(e) => {
                    return Err(h.refuse(
                        OpenStage::Rewind,
                        ExitKind::SnapshotRefused,
                        format!("--rewind: the first capture was refused: {}", e.why),
                    ));
                }
            }
            a.machine.set_rewind_due(Some(rw.next_due()));
            for n in a.machine.nodes_mut() {
                let _ = n.set_switch(Switch::RewindTriggers(true));
            }
            drv.ring = Some(rw);
        }
        if o.run.restarts {
            for n in a.machine.nodes_mut() {
                let _ = n.set_switch(Switch::Restarts(true));
            }
        }
        let start_steps = a.machine.steps();
        drv.speed_next = start_steps.saturating_add(o.instruments.speed_every);
        // the run's budget, against which the machine measures the switched-off jump and a switch-off's wake, whatever
        // slices the frontend runs: --steps from here; with an interactive session or a host link and no --steps,
        // until stopped; otherwise each slice is the budget (a frontend's own loop)
        let forever = o.run.interactive || o.links.fbus_tcp.is_some() || o.links.ir_tcp.is_some();
        let budget = match o.run.steps {
            0 if forever => Some(RUN_FOREVER),
            0 => None,
            n => Some(n),
        };
        a.machine.set_run_end(budget.map(|n| start_steps.saturating_add(n)));
        let mut events: Vec<Event> = Vec::with_capacity(h.lines.len() + h.flushes.len() + 1);
        let mut flushes = h.flushes.iter().copied().peekable();
        for (k, line) in h.lines.into_iter().enumerate() {
            while flushes.next_if(|&f| f == k).is_some() {
                events.push(Event::Flush);
            }
            events.push(crate::drivers::line_event(0, line.stream, line.text));
        }
        if flushes.next().is_some() {
            events.push(Event::Flush);
        }
        if o.snapshots.restore.is_some() {
            events.push(Event::Flush);
        }
        drv.events = events;
        // the built-in landmark set the assembly resolved, when the session asked for one and gave no file
        let builtin = if inputs.builtin_signatures && inputs.signatures.is_none() {
            dct4::builtin_signatures(&a.resolved)
        } else {
            None
        };
        let header = Box::new(replay_header(&o, (inputs, laid), builtin, &a, a.behaviour()));
        // the live sources: the camera's opening scene kept for a live picture's end (when a camera is fitted);
        // `--mic live` makes the microphone live (silent until its first push)
        let mic_live = o.mic.as_ref().is_some_and(MicOptions::is_live);
        if mic_live && let Some((n, m, _)) = a.machine.microphone(0) {
            let _ = a.machine.nodes_mut()[n].set_mic_live(m, true);
        }
        let base = a.machine.camera(0).and(scene);
        let live = Box::new(Live::new(base, o.camera.is_live(), mic_live));
        let mut s = Session {
            options: o,
            assembled: a,
            ident,
            handset,
            drivers: drv,
            live,
            start_steps,
            ended: None,
            powered_off: false,
            paused: false,
            broken: None,
            load_taken_by: None,
            load_apart: None,
            dropped_ups: 0,
            trace: Vec::new(),
            lst1: Vec::new(),
            lst1_counts: [0; 3],
            lst1_from: None,
            screens: Vec::new(),
            header,
            ended_run: false,
            report: Report::default(),
            exit: ExitKind::Ok,
            end_snapshot_step: None,
            end_snapshot_error: None,
            speed: inputs.speed.clone(),
            sim_made: None,
            asleep: crate::xlat::Asleep::default(),
        };
        // the DR4T header (and a restored run's nothing more) for the frontend's file
        {
            let mut t = Vec::new();
            for n in s.assembled.machine.nodes_mut() {
                let _ = Inspect::drain_trace(n, names::BUS_TRACE, &mut t);
            }
            s.trace = t;
        }
        s.copy_frames_quietly();
        // a restored machine's built-in sounds: asked of the host before its first step
        if s.options.snapshots.restore.is_some() {
            s.sounds_after_load();
        }
        Ok(s)
    }

    /// Copies every display's frame as the build left it, through its owner's frame source, without a `FrameReady`.
    fn copy_frames_quietly(&mut self) {
        let machine = &self.assembled.machine;
        self.screens = (0..machine.displays())
            .map(|i| {
                let mut screen = Screen::default();
                if let Some((_, d)) = machine.display(i) {
                    let _ = screen.copy(d);
                }
                screen
            })
            .collect();
    }
}

/// The replay log's header: the canonical options; the start media's SHA-256s, the image's first (under its board slot,
/// `Assembled::image_slot`), then each other medium the frontend gave (`laid` beside it, or still in
/// `SessionInputs::media`: [`media`]) in the machine's order and the kept SIM card's contents ([`media::SIM`]); the RTC the machine started from; every host blob's SHA-256; and the machine's
/// behaviour number (`behaviour`). The landmark set is a blob either way: a `--signatures` file by its text's SHA-256,
/// the built-in set the assembly resolved (`builtin`) by its identity (`SetDef::identity`).
fn replay_header(
    o: &SessionOptions,
    (inputs, laid): (&SessionInputs, &[media::LaidSum]),
    builtin: Option<&SetDef<'_>>,
    a: &Assembled,
    behaviour: u32,
) -> ReplayHeader {
    let mut blobs = Vec::new();
    let mut start_media = Vec::new();
    let image_slot = a.image_slot();
    if let Some(Ok(b)) = &inputs.image {
        let h = sha256(b);
        start_media.push((MediaSlot(image_slot.clone()), h));
        blobs.push((BlobKind::Image, h));
    }
    for slot in a.surface.media_slots().filter(|s| *s != image_slot) {
        if let Some(sum) = laid.iter().find(|(s, _)| s.0 == slot) {
            start_media.push(sum.clone());
        } else if let Some((s, Ok(b))) = inputs.media.iter().find(|(s, _)| s.0 == slot) {
            start_media.push((s.clone(), sha256(b)));
        }
    }
    if let Some((s, Ok(b))) = inputs.media.iter().find(|(s, _)| s.0 == media::SIM) {
        start_media.push((s.clone(), sha256(b)));
    }
    for (kind, i) in [
        (BlobKind::Ppm, &inputs.ppm),
        (BlobKind::Pmm, &inputs.pmm),
        (BlobKind::Restore, &inputs.restore),
    ] {
        if let Some(Ok(b)) = i {
            blobs.push((kind, sha256(b)));
        }
    }
    match (&inputs.signatures, builtin) {
        (Some(Ok(t)), _) => blobs.push((BlobKind::Signatures, sha256(t.as_bytes()))),
        (None, Some(set)) => blobs.push((BlobKind::Signatures, set.identity())),
        _ => {}
    }
    if let Some(Ok(t)) = &inputs.scenario {
        blobs.push((BlobKind::Scenario, sha256(t.as_bytes())));
    }
    if let Some(Ok(b)) = inputs.dsp_script.as_deref() {
        blobs.push((BlobKind::DspScript, sha256(b)));
    }
    // the built-in sounds the host gives: the set, by its identity
    if inputs.sounds {
        blobs.push((BlobKind::Sounds, ngfxe_sounds::SET_SHA256));
    }
    let rtc = match &inputs.rtc {
        Some(Ok(r)) => *r,
        _ => None,
    };
    let mut options = o.clone();
    options.board.usb_cable = a
        .surface
        .connector("pop-port")
        .is_some_and(|c| c.plug("usb-cable").is_some());
    // it names itself and has no plug key, so the board's own description tells it
    options.board.stereo_headset = ngfxe_desc::connector::find(a.resolved.board.connectors, "pop-port")
        .is_some_and(|c| c.option("stereo-headset").is_some());
    ReplayHeader {
        headset_jack: a.surface.connector("headset-jack").is_some(),
        options,
        start_media,
        rtc,
        blobs,
        machine_behaviour: Some(behaviour),
    }
}
