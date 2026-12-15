// SPDX-License-Identifier: MPL-2.0

//! The header lines in the run's order, each late option refused at its point, and the scenario loaded.

use super::*;

/// The refusal at the header's current point: what was printed so far, then its line.
pub(super) fn refused(h: &mut Header, e: OpenError) -> OpenError {
    core::mem::replace(
        h,
        Header {
            quiet: false,
            lines: Vec::new(),
            flushes: Vec::new(),
        },
    )
    .refuse_with(e)
}

/// Prints the header in the run's order, refusing each late option at its point, and loads the scenario.
#[inline(never)]
pub(super) fn header(
    b: &mut Built<'_>,
    o: &SessionOptions,
    inputs: &SessionInputs,
) -> Result<Option<Scenario>, OpenError> {
    let a = &mut b.assembled;
    let h = &mut b.h;
    let l = &mut b.l;
    for line in &b.opened {
        h.say(line.clone());
    }
    h.say(a.entry_line());
    h.say("overrides none");
    let jedec = o.board.flash_id.map_or(
        (
            u32::from(a.facts.nor_jedec.mfr),
            u32::from(a.facts.nor_jedec.dev),
            u32::from(a.facts.nor_jedec.ext),
        ),
        |j| (j.mfr, j.dev, j.ext),
    );
    h.say(a.nor_line(jedec));
    if let Some(p) = &b.pmm_line {
        h.say(p.clone());
    }
    // --- the panel, the camera ---------------------------------------------------------------------------------------
    if let Err(e) = core::mem::replace(&mut l.panel, Ok(PanelChoice::Board)) {
        return Err(refused(h, e));
    }
    if let Err(e) = core::mem::replace(&mut l.camera, Ok(CameraChoice::Pattern)) {
        return Err(refused(h, e));
    }
    let built = ReportAsk::Built {
        jedec: [jedec.0, jedec.1, jedec.2],
        jedec_given: o.board.flash_id.is_some(),
        scene: &l.scene_name,
    };
    for line in node_lines(a, &built) {
        h.say(line);
    }
    // --- the ADC, the battery, the power key -------------------------------------------------------------------------
    if let Err(e) = core::mem::replace(&mut l.adc, Ok(Vec::new())) {
        return Err(refused(h, e));
    }
    if let Err(e) = core::mem::replace(&mut l.battery, Ok(None)) {
        return Err(refused(h, e));
    }
    for line in node_lines(a, &ReportAsk::Supply) {
        h.say(line);
    }
    h.say(ngfxe_emu_script::keys::power_hold_line(a.power_hold));
    // --- the RTC's backup cell ---------------------------------------------------------------------------------------
    if let Some(path) = &o.rtc.file {
        match &inputs.rtc {
            Some(Err(e)) => {
                return Err(refused(
                    h,
                    OpenError::new(
                        OpenStage::Rtc,
                        ExitKind::Usage,
                        format!("--rtc {}: {}", path.as_str(), e.why),
                    ),
                ));
            }
            Some(Ok(Some(r))) => h.say(format!(
                "rtc       {}: day {} {:02}:{:02}:{:02} on the counter",
                path.as_str(),
                r.seconds / 86_400,
                r.seconds / 3600 % 24,
                r.seconds / 60 % 60,
                r.seconds % 60
            )),
            _ => h.say(format!(
                "rtc       {}: new (an empty backup cell; the RTC starts at 0)",
                path.as_str()
            )),
        }
    }
    // --- the SIM, the microphone -------------------------------------------------------------------------------------
    if let Err(e) = core::mem::replace(&mut l.sim, Ok(Holder::Mini)) {
        return Err(refused(h, e));
    }
    for line in node_lines(a, &ReportAsk::Sim) {
        h.say(line);
    }
    match media::lay_sim(inputs, o, a) {
        Ok(Some(line)) => h.say(line),
        Ok(None) => {}
        Err(e) => return Err(refused(h, e)),
    }
    if let Some(m) = &o.mic {
        match &inputs.mic {
            // silence (`--mic none`): no file, no line
            _ if m.is_silent() => {}
            // the host's microphone: no file to judge
            _ if m.is_live() => {
                for line in node_lines(a, &ReportAsk::Microphone { file: None }) {
                    h.always(line);
                }
            }
            Some(Ok(p)) if p.rate != 0 => {
                let file = Some(m.wav.as_str());
                for line in node_lines(a, &ReportAsk::Microphone { file }) {
                    h.always(line);
                }
            }
            _ => {
                return Err(refused(
                    h,
                    OpenError::new(
                        OpenStage::Mic,
                        ExitKind::Usage,
                        format!("--mic {}: not a mono 16-bit PCM WAV", m.wav.as_str()),
                    ),
                ));
            }
        }
    }
    // --- the chipset's lines, OSMO, the debug modes, the landmarks ---------------------------------------------------
    for line in node_lines(a, &ReportAsk::Chipset) {
        h.say(line);
    }
    for line in node_lines(a, &ReportAsk::TraceWindow) {
        h.say(line);
    }
    if o.machine.swi_nop {
        let _ = a.machine.step_node_mut().set_switch(Switch::SwiNop);
        h.say("swi       NO-OP [debug]: an SWI completes with nothing entered -- NOT the ARM7TDMI (--swi-nop)");
    }
    if let Some(ab) = o.machine.abort_at {
        let _ = a.machine.step_node_mut().set_switch(Switch::AbortAt {
            step: ab.step,
            fetch: ab.fetch,
        });
        h.always(format!(
            "abort-at  [debug] the bus refuses the first CPU {} at or after step {} -- nothing patched; the guest's \
             own handler answers it",
            if ab.fetch { "instruction fetch" } else { "data access" },
            ab.step
        ));
    }
    h.say(a.landmarks_line());
    // --- the trace, the flash check, the folds ----------------------------------------------------------------------
    if inputs.trace_refused {
        let t = o.instruments.trace.as_ref().map_or("", |p| p.as_str());
        return Err(refused(
            h,
            OpenError::new(OpenStage::Trace, ExitKind::Usage, format!("cannot write trace {t}")),
        ));
    }
    for line in a.flash_check.lines() {
        h.say(line);
    }
    if a.flash_check.fails_run(o.media.expect_sha256.is_some()) {
        return Err(refused(h, spec::flash_check_refusal(a.flash_check.code)));
    }
    if let Err(e) = core::mem::replace(&mut l.fold_at, Ok(Vec::new())) {
        return Err(refused(h, e));
    }
    // --- the scripted user -------------------------------------------------------------------------------------------
    let scn = match &o.scripts.scenario {
        None => None,
        Some(path) => {
            let p = path.as_str();
            let shots = o.scripts.scenario_shots.as_ref().map_or("", |s| s.as_str());
            let pad = b.pad.unwrap_or(&ngfxe_desc::Keypad::NONE);
            // the view the script is read against: the panel's, with the firmware's frame in it (its regions' origin)
            let view = a.machine.display(0).map(|(_, d)| {
                let (cols, rows) = d.size();
                scenario::ScnView {
                    cols,
                    rows,
                    frame: d.frame_rect(),
                }
            });
            let loaded = match (view, &inputs.scenario) {
                (None, _) => Err(String::from("needs a panel")),
                (Some(view), Some(Ok(text))) => {
                    let board = scenario::Board {
                        pad,
                        connectors: a.resolved.board.connectors,
                    };
                    Scenario::load_in(p, text.as_bytes(), view, &board, shots)
                }
                _ => Err(format!("cannot read {p}")),
            };
            match loaded {
                Ok(s) => Some(s),
                Err(why) => {
                    return Err(refused(
                        h,
                        OpenError::new(
                            OpenStage::Scenario,
                            ExitKind::Usage,
                            format!("--scenario {p}: {}", scenario::cut(&why, scenario::ERR_CAP - 1)),
                        ),
                    ));
                }
            }
        }
    };
    // --- the host links: the frontend's endpoint listens; its address, or why not ------------------------------------
    if o.links.ir_tcp.is_some() && a.facts.ir.is_none() {
        // before any link is said to listen: a refusal is the last thing a run says
        return Err(refused(
            h,
            OpenError::new(
                OpenStage::IrTcp,
                ExitKind::Usage,
                format!(
                    "--ir-tcp: this phone has no infrared (board {}). Leave out --ir-tcp; its cable works (--fbus-tcp)",
                    a.facts.board_id
                ),
            ),
        ));
    }
    if let Some(t) = &o.links.fbus_tcp {
        if spec::parse_listen(t).is_none() {
            return Err(refused(h, spec::listen_refusal("--fbus-tcp", t)));
        }
        match &inputs.listening[0] {
            Some(Ok(addr)) => {
                h.always(format!("fbus-tcp  listening on {addr} (the phone's FBUS cable)"));
                h.flush();
            }
            Some(Err(why)) => {
                return Err(refused(
                    h,
                    OpenError::new(OpenStage::FbusTcp, ExitKind::Usage, format!("--fbus-tcp {t}: {why}")),
                ));
            }
            None => {}
        }
    }
    if let (Some(t), Some(ir)) = (&o.links.ir_tcp, a.facts.ir) {
        if spec::parse_listen(t).is_none() {
            return Err(refused(h, spec::listen_refusal("--ir-tcp", t)));
        }
        match &inputs.listening[1] {
            Some(Ok(addr)) => {
                h.always(format!("ir-tcp    listening on {addr} (the air in front of {ir})"));
                h.flush();
            }
            Some(Err(why)) => {
                return Err(refused(
                    h,
                    OpenError::new(OpenStage::IrTcp, ExitKind::Usage, format!("--ir-tcp {t}: {why}")),
                ));
            }
            None => {}
        }
    }
    // --- the sound's file: the frontend opened it here, or could not -------------------------------------------------
    if let (Some(p), true) = (&o.outputs.audio_out, inputs.audio_out_refused) {
        return Err(refused(
            h,
            OpenError::new(
                OpenStage::AudioOut,
                ExitKind::Usage,
                format!("--audio-out {}: cannot create it", p.as_str()),
            ),
        ));
    }
    Ok(scn)
}
