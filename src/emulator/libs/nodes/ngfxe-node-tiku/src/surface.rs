// SPDX-License-Identifier: MPL-2.0

//! The node's part of the user's surface and its inspectors: its display (the panel on the display port), its keys
//! (`crate::keys`) and its sound, the mixer's only stream (`crate::codec`). A run reads its media (the NOR, then the
//! NAND's array), its report (the run's counts, `--watch-pc`'s capture, the probes' tables, the folds, the coverage
//! table and the sound's: the codec interface, the mixer, the fold) and the DR4T bus trace (`--trace`). The instruction
//! trace (`--lstrace`, LST1) and the MDI transcript are the UPP node's; `ngfxe run` refuses them for a TIKU image.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use ngfxe_emu_core::inspect::{Inspect, Inspection, InspectorInfo, InspectorKind, TraceCounts, names};
use ngfxe_emu_core::surface::{
    Applied, Camera, CameraScene, FrameSource, HostPort, Input, Light, MediaView, Microphone, Panel, PhoneIo, PortKind,
    ReportAsk, ReportSection, ReportValue, RtcBackup, SoundStream, SurfaceParts, Switch,
};
use ngfxe_emu_instruments::probe::Probe;

use crate::bluetooth::{AIR_WAITS, BT_PORT};
use crate::{NAND_SLOT, NOR_SLOT, TikuNode, USB_PORT};

/// The microphone's name.
const MIC: &str = "mic";

/// The node's only sound stream, the mixer's (`crate::codec`).
pub(crate) const SOUND: &str = "sound";

/// The FBUS cable's host port, the first: ACCIF's UART, the 2G body's, as the UPP node's.
pub(crate) const FBUS_PORT: &str = "fbus";
/// The infrared's, where the board fits a transceiver: ACCIF's too.
pub(crate) const IR_PORT: &str = "ir";

impl TikuNode {
    /// The host's ports, in their order: the cable's, then the infrared's, the Bluetooth module's and the USB's where the
    /// board fits one.
    fn ports(&self) -> impl Iterator<Item = &'static str> {
        let d = &self.fab().d;
        let fitted = [
            Some(FBUS_PORT),
            d.ir.is_some().then_some(IR_PORT),
            d.bt.is_some().then_some(BT_PORT),
            d.usb.fitted().then_some(USB_PORT),
        ];
        fitted.into_iter().flatten()
    }

    /// The run's counts, the `steps` section's lines: the core's (its time among them), the ROM's entries and the second
    /// flash's.
    fn steps_lines(&self) -> Vec<String> {
        let f = self.fab();
        let c = self.core().counts();
        let mut lines = alloc::vec![
            format!(
                "steps     {} step(s), {} instruction(s), irq {} fiq {} swi {} undef {} pabt {} dabt {}",
                f.cx.steps, c.steps, c.irq, c.fiq, c.swi, c.undef, c.pabt, c.dabt
            ),
            self.mcu_time_line(),
            format!(
                "nand      {} command(s), {} not modelled",
                f.d.nand.n_commands, f.d.nand.n_unmodelled
            ),
        ];
        if let Some(s) = f.d.slot.as_deref() {
            lines.push(format!(
                "card      {} command(s), {} unanswered; {} sector(s) read, {} written; {} time-out(s)",
                s.card.n_commands, s.card.n_unanswered, s.card.n_read, s.card.n_written, s.run.n_timeouts
            ));
        }
        for (e, n) in crate::bootrom::ENTRIES.iter().zip(f.rom_calls) {
            lines.push(format!("rom       0x{:03X} ({}): {n} call(s)", e.off, e.name));
        }
        // the parts beside the power chip and on the pins, where the board fits them
        let mut part = String::new();
        if let Some(z) = f.d.zocus.as_ref() {
            let _ = z.report(&mut part);
        }
        if let Some(t) = f.d.tuner.as_ref() {
            let _ = t.tuner.report(&mut part);
        }
        if let Some(c) = f.d.camera.as_deref() {
            let _ = c.report(&f.d.ccp, &mut part);
        }
        if let Some(a) = f.d.accline.as_deref() {
            lines.push(a.words());
            let _ = a.report(&mut part);
        }
        // the radio: MFI's paths, the RF die, the cell's air, the wires
        let _ = f.d.mfi.rx.report(&mut part);
        let _ = f.d.mfi.fsm.report(&mut part);
        let _ = f.d.mfi.tx.report(&mut part);
        let _ = f.d.radio.report(&mut part);
        let _ = f.d.dbus.report(&mut part);
        lines.extend(part.lines().map(String::from));
        lines
    }

    /// The MCU's time since the run began (or the machine was loaded): its instructions, their cycles, the cycles an
    /// instruction and the memory's share of them (`crate::clock`), its clock now.
    fn mcu_time_line(&self) -> String {
        let cen = self.core().census();
        let eighths = u64::from(ngfxe_cpu_arm::arch::UNITS);
        // thousandths of a cycle an instruction
        let per = |units: u64| units.saturating_mul(1000) / cen.insns.max(1).saturating_mul(eighths);
        let (cpi, fold) = (per(cen.units), per(cen.fold));
        let (num, den) = self.core().clock().ratio();
        let khz = crate::TIME_BASE.master_hz().saturating_mul(den) / num.max(1) / 1000;
        format!(
            "mcu       {} instruction(s) in {} cycle(s): {}.{:03} cycles an instruction, {}.{:03} of them the memory's; \
             the clock now {}.{:03} MHz",
            cen.insns,
            cen.units / eighths,
            cpi / 1000,
            cpi % 1000,
            fold / 1000,
            fold % 1000,
            khz / 1000,
            khz % 1000
        )
    }

    /// The network the node's radio camps on, lent to the host side (`ngfxe-assembly`'s `World`) with the node's
    /// effects and step count, so the network's pump prints its lines in place among the node's.
    pub fn network_lent(&mut self) -> (&mut dyn ngfxe_bts::Network, &mut ngfxe_emu_core::Effects, u64) {
        let f = self.fab_mut();
        (&mut *f.d.net, &mut f.cx.fx, f.cx.steps)
    }

    /// The network the node's radio camps on. Whether the radio hears a cell is [`ngfxe_bts::Network::on_air`]'s:
    /// `--net off` still builds the network, and the radio hears none of it.
    #[must_use]
    pub fn network(&self) -> &dyn ngfxe_bts::Network {
        &*self.fab().d.net
    }
}

impl PhoneIo for TikuNode {
    /// Every part of the panel, and the radio the network binds (`crate::outputs`).
    fn answers(&self) -> SurfaceParts {
        crate::outputs::ANSWERS
    }

    fn panel(&self) -> Panel {
        self.panel_now()
    }

    /// The board's lights at their power chip outputs' levels (`crate::outputs`).
    fn lights(&self, out: &mut Vec<Light>) {
        self.lights_now(out);
    }

    /// A key of the board's set moved (`crate::keys`), a plug (`crate::plugs`) or an identified accessory
    /// (`crate::accline`); any other input is unsupported.
    fn input(&mut self, input: &Input) -> Applied {
        match *input {
            Input::Key { id, down } => self.key_input(id, down),
            Input::Plug { id, how } => self.plug_input(id, how),
            Input::Accessory { word, how } => self.accessory_input(word, how),
            _ => Applied::Unsupported,
        }
    }

    /// The panel on the display port, where the board fits one.
    fn displays(&self) -> usize {
        usize::from(self.fab().d.panel.is_some())
    }

    /// The panel's glass ([`ngfxe_part_display::Lcd`]'s frame source).
    fn display(&self, i: usize) -> Option<&dyn FrameSource> {
        match i {
            0 => self.fab().d.panel.as_deref().map(|p| &p.lcd as &dyn FrameSource),
            _ => None,
        }
    }

    fn media(&self) -> usize {
        crate::MEDIA.len() + usize::from(self.fab().d.slot.is_some())
    }

    /// The NOR die, then the NAND's array ([`crate::MEDIA`]), then a card in the slot.
    fn medium(&self, i: usize) -> Option<MediaView<'_>> {
        let f = self.fab();
        match i {
            0 => Some(MediaView::new(NOR_SLOT, f.stores.source(f.ids.nor)?)),
            1 => Some(MediaView::new(NAND_SLOT, f.stores.source(f.d.nand.array_store())?)),
            2 => Some(MediaView::new(crate::MMC_SLOT, f.d.slot.as_deref()?.card.image())),
            _ => None,
        }
    }

    fn memory_card_changes(&self) -> Option<u64> {
        self.fab().d.slot.as_deref().map(|s| s.card.changes())
    }

    fn memory_card(&self) -> Option<ngfxe_card::Image> {
        self.fab().d.slot.as_deref().map(|s| s.card.image().clone())
    }

    /// The power chip's clock, with its alarm and calibration registers.
    fn rtc(&self) -> Option<RtcBackup> {
        let f = self.fab();
        Some(f.d.uem.rtc_save(f.cx.now).into())
    }

    fn sim_card(&self) -> Option<Vec<u8>> {
        self.fab().d.card.as_ref().map(|c| c.backend().kept())
    }

    fn lay_sim_card(&mut self, kept: &[u8]) -> Result<bool, &'static str> {
        match self.fab_mut().d.card.as_mut() {
            Some(c) => c.backend_mut().lay(kept).map(|()| true),
            None => Ok(false),
        }
    }

    /// One: the mixers', at `ngfxe-part-audio`'s rate, in stereo (`ngfxe_part_audio::render_pairs`).
    fn sounds(&self) -> usize {
        1
    }

    fn sound(&self, i: usize) -> Option<SoundStream> {
        (i == 0).then_some(SoundStream {
            name: SOUND,
            rate: ngfxe_part_audio::AUDIO_RATE,
            channels: 2,
        })
    }

    /// Renders the mixers up to the node's time.
    fn render_sound(&mut self, stream: usize, sink: &mut dyn FnMut(&[i16])) {
        if stream == 0 {
            let f = self.fab_mut();
            let now = f.cx.now;
            ngfxe_part_audio::render_pairs(&mut f.d.audio, &mut f.d.side, now, sink);
        }
    }

    fn sound_samples(&self, stream: usize) -> u64 {
        if stream == 0 { self.fab().d.audio.pos() } else { 0 }
    }

    /// The camera's sensor, where one is fitted (`crate::camera`).
    fn cameras(&self) -> usize {
        usize::from(self.fab().d.camera.is_some())
    }

    fn camera(&self, i: usize) -> Option<Camera> {
        let c = self.fab().d.camera.as_deref().filter(|_| i == 0)?;
        Some(c.surface())
    }

    fn set_camera_scene(&mut self, camera: usize, scene: CameraScene) -> bool {
        match self.fab_mut().d.camera.as_deref_mut() {
            Some(c) if camera == 0 => c.show(scene),
            _ => false,
        }
    }

    fn camera_reads(&self, camera: usize) -> u64 {
        let c = self.fab().d.camera.as_deref().filter(|_| camera == 0);
        c.map_or(0, |c| c.sensor.scene_reads())
    }

    fn camera_preview(&self, camera: usize, width: u32, height: u32, rgb: &mut [u8]) -> bool {
        let fits = u64::from(width) * u64::from(height) * 3 == rgb.len() as u64 && width > 0 && height > 0;
        match self.fab().d.camera.as_deref().filter(|_| camera == 0 && fits) {
            Some(c) => {
                c.sensor.preview(width, height, rgb);
                true
            }
            None => false,
        }
    }

    fn speed_switches(&self) -> &'static [&'static str] {
        &crate::levers::ALL
    }

    fn app_speed_switches(&self) -> &'static [&'static str] {
        &[crate::levers::TWO_CORES]
    }

    fn set_speed(&mut self, name: &str, on: bool) -> bool {
        self.set_lever(name, on)
    }

    fn set_switch(&mut self, switch: Switch) -> bool {
        let Switch::DspReadsOn(on) = switch else {
            return false;
        };
        for d in self.fab.dsps.iter_mut() {
            d.reads_on = on;
        }
        true
    }

    fn take_xlat_caches(&mut self) -> Option<ngfxe_emu_core::XlatCaches> {
        TikuNode::take_xlat_caches(self)
    }

    fn put_xlat_caches(&mut self, caches: ngfxe_emu_core::XlatCaches) -> Result<(), ngfxe_emu_core::XlatCaches> {
        TikuNode::put_xlat_caches(self, caches)
    }

    fn xlat_queued(&self) -> usize {
        TikuNode::xlat_queued(self)
    }

    fn xlat_settle(&mut self, budget_us: u64) -> usize {
        TikuNode::xlat_settle(self, budget_us)
    }

    fn set_xlat_recording(&mut self, on: bool) {
        TikuNode::set_xlat_recording(self, on);
    }

    fn xlat_records(&self) -> usize {
        TikuNode::xlat_records(self)
    }

    fn xlat_store(&self, key: &ngfxe_emu_core::xlat::store::Key) -> Option<Vec<u8>> {
        TikuNode::xlat_store(self, key)
    }

    fn put_xlat_store(&mut self, bytes: &[u8], key: &ngfxe_emu_core::xlat::store::Key) -> Result<(), &'static str> {
        TikuNode::put_xlat_store(self, bytes, key)
    }

    /// The outputs' cadence: the call's far end (`crate::sounds`).
    fn tick_outputs(&mut self) {
        self.sounds_tick();
    }

    /// The microphone into the codec interface (`crate::codec`).
    fn microphones(&self) -> usize {
        1
    }

    fn microphone(&self, i: usize) -> Option<Microphone> {
        if i != 0 {
            return None;
        }
        let f = self.fab();
        let mic = &f.d.mic;
        Some(Microphone {
            name: MIC,
            rate: ngfxe_part_audio::MIC_RATE,
            channels: 1,
            live: mic.is_live(),
            listening: f.d.uem.microphone_on() || f.d.headset_listens(),
            ahead: mic.live_ahead(f.cx.now),
            stats: mic.live_stats(),
        })
    }

    fn set_mic_live(&mut self, mic: usize, live: bool) -> bool {
        if mic != 0 {
            return false;
        }
        let hz = crate::TIME_BASE.step_hz();
        let f = self.fab_mut();
        f.d.mic.set_live(live.then_some(hz));
        f.beside_hears();
        true
    }

    fn mic_push(&mut self, mic: usize, samples: &[i16], target: u64) -> bool {
        if mic != 0 {
            return false;
        }
        let f = self.fab_mut();
        let now = f.cx.now;
        let taken = f.d.mic.live_push(now, samples, target).is_some();
        f.beside_hears();
        taken
    }

    fn mic_restart(&mut self, mic: usize) {
        if mic == 0 {
            let f = self.fab_mut();
            f.d.mic.live_reset();
            f.beside_hears();
        }
    }

    fn mic_level(&self, mic: usize) -> Option<u16> {
        (mic == 0).then(|| self.fab().d.mic.take_level())
    }

    fn sound_wants(&mut self, out: &mut Vec<[u8; 32]>) {
        self.fab_mut().d.sounds.drain_wants(out);
    }

    fn sounds_waiting(&mut self, out: &mut Vec<[u8; 32]>) {
        self.sounds_called_for();
        self.fab_mut().d.sounds.waiting(out);
    }

    fn sound_supply(&mut self, sha256: [u8; 32], content: &ngfxe_emu_core::surface::SoundContent) -> bool {
        let d = &mut self.fab_mut().d;
        if !(d.sounds.awaits(&sha256) && d.sounds.give(sha256, content.clone())) {
            return false;
        }
        // heard from this step on, as a restored machine must hear it (`crate::sounds`)
        crate::sounds::given_now(d, sha256, content);
        self.fab_mut().beside_hears();
        true
    }

    /// The FBUS cable's UART (ACCIF's), which the factory's first boot talks to the phone through, the infrared's, the
    /// Bluetooth module's air (the frames of `ngfxe_bluetooth::air`) and the USB cable's (`crate::usb`).
    fn host_ports(&self, out: &mut Vec<HostPort>) {
        out.extend(self.ports().map(|name| HostPort {
            name,
            kind: if name == USB_PORT {
                PortKind::Usb
            } else {
                PortKind::Uart
            },
        }));
    }

    fn port_send(&mut self, port: usize, bytes: &[u8]) -> usize {
        let name = self.ports().nth(port);
        let f = self.fab_mut();
        match name {
            Some(FBUS_PORT) => f.d.accif.host_send(bytes),
            Some(IR_PORT) => f.d.accif.ir_host_send(f.cx.now, bytes),
            Some(BT_PORT) => f.d.bt.as_deref_mut().map_or(0, |b| b.chip.controller.air_in(bytes)),
            Some(USB_PORT) => f.d.usb.port.offer(bytes),
            _ => 0,
        }
    }

    fn port_recv(&mut self, port: usize, out: &mut [u8]) -> usize {
        let name = self.ports().nth(port);
        let d = &mut self.fab_mut().d;
        match name {
            Some(FBUS_PORT) => d.accif.host_recv(out),
            Some(IR_PORT) => d.accif.ir_host_recv(out),
            Some(BT_PORT) => d.bt.as_deref_mut().map_or(0, |b| b.chip.controller.air_out(out)),
            Some(USB_PORT) => d.usb.port.collect(out),
            _ => 0,
        }
    }

    /// The air's: `AIR_WAITS` while a frame waits for the module's time, before which it takes no other.
    fn port_pending(&self, port: usize) -> u32 {
        let d = &self.fab().d;
        match self.ports().nth(port) {
            Some(FBUS_PORT) => d.accif.host_pending(),
            Some(IR_PORT) => d.accif.ir_host_pending(),
            Some(BT_PORT) if d.bt.as_deref().is_some_and(|b| b.chip.controller.air_waits()) => AIR_WAITS,
            _ => 0,
        }
    }

    fn port_live(&self, port: usize) -> bool {
        let d = &self.fab().d;
        match self.ports().nth(port) {
            Some(IR_PORT) => d.accif.ir_hears(),
            Some(BT_PORT) => d.bt.as_deref().is_some_and(|b| b.chip.controller.on_air()),
            _ => true,
        }
    }

    fn report(&mut self, ask: &ReportAsk<'_>, out: &mut Vec<ReportSection>) {
        match ask {
            ReportAsk::Run { top } => {
                out.push(ReportSection::of("steps", self.steps_lines()));
                if let Some(w) = self.fab().run.watch_pc_report() {
                    out.push(w.section());
                }
                // the network the radio camps on
                let mut net = String::new();
                let _ = self.fab().d.net.report(&mut net);
                out.push(ReportSection::of("vnet", net.lines().map(String::from).collect()));
                // the USB cable, where a PC spoke through it (`crate::usb`)
                let u = &self.fab().d.usb;
                if u.port.n_transactions != 0 {
                    let line = format!(
                        "usb       {} transaction(s); {} packet(s) taken, {} sent; {} use(s) of what has no model, {} \
                         frame(s) of the PC's refused",
                        u.port.n_transactions, u.chip.n_in, u.chip.n_out, u.chip.n_unmodelled, u.port.n_refused
                    );
                    out.push(ReportSection::of("usb", alloc::vec![line]));
                }
                // the DSPs' runs by how they ended (`crate::run_ends`), in LLE mode
                if self.dsp_agents().is_some() {
                    let mut lines = self.fab().ends.lines();
                    lines.push(self.fab().dues.line());
                    out.push(ReportSection::of("dsp-runs", lines));
                }
                // the MCU's leads over an awake DSP (`crate::mcu_lead`), where the switch is on or one was taken
                let lead = self.mcu_lead_stats();
                if self.fab().levers.mcu_lead || lead.leads != 0 {
                    out.push(ReportSection::of("mcu-lead", lead.lines()));
                }
                // the two DSPs' windows apart (`crate::dsps_apart`), where the switch is on or one was taken
                let apart = self.dsps_apart_stats();
                if self.fab().levers.dsps_apart || apart.windows != 0 {
                    let mut lines = apart.lines();
                    lines.push(self.dsps_apart_ports());
                    out.push(ReportSection::of("dsps-apart", lines));
                }
                // the A-DSP on a core of its own (`crate::beside`), where it was
                out.push(ReportSection::of("two-cores", self.two_cores_lines()));
                if let Some(r) = self.fab().obs.probe.get().map(|p| p.report(*top)) {
                    out.extend(r.sections());
                }
            }
            ReportAsk::Folds => out.push(ReportSection::of("fold", self.fab().run.guard.report().collect())),
            // the battery's charge, where one was chosen: at the start, and at the end
            ReportAsk::Supply => {
                if let Some(l) = self.fab().d.pack.line() {
                    out.push(ReportSection::of("battery", alloc::vec![l]));
                }
            }
            ReportAsk::Power => {
                let f = self.fab_mut();
                let sw = crate::battery::switch(f.d.uem.charge_switch(f.cx.now));
                if let Some(l) = f.d.pack.end_line(f.cx.now, sw) {
                    out.push(ReportSection::of("battery", alloc::vec![l]));
                }
            }
            // the codec interface and the mixer: the sound the host heard (`crate::codec`)
            ReportAsk::Outputs => {
                let d = &self.fab().d;
                let mut text = String::new();
                let _ = d.codec.report(&mut text);
                let _ = d.audio.report(&mut text);
                let _ = core::fmt::Write::write_fmt(
                    &mut text,
                    format_args!(
                        "stereo    {} pair(s), {} of them with two different words, {} lone word(s) dropped\n",
                        d.stereo.n_pairs, d.stereo.n_apart, d.stereo.n_lone
                    ),
                );
                let mut lines: Vec<String> = text.lines().map(String::from).collect();
                if d.mic_default && !d.mic.samples().is_empty() {
                    let m = &ngfxe_sounds::MIC_TEST_PHRASE;
                    lines.push(format!(
                        "audio     microphone: the built-in sample, \"{}\" ({}), {:.2} s from the phone's first listening, \
                         again {} s after its end",
                        m.title,
                        m.author,
                        d.mic.samples().len() as f64 / f64::from(ngfxe_part_audio::MIC_RATE),
                        crate::sounds::MIC_PAUSE / ngfxe_part_audio::MIC_RATE as usize
                    ));
                }
                out.push(ReportSection::of("audio", lines));
            }
            ReportAsk::Microphone { file } => {
                let line = match file {
                    Some(path) => format!(
                        "mic       {path}: {:.2} s, heard from its start each time the phone listens",
                        self.fab().d.mic.samples().len() as f64 / f64::from(ngfxe_part_audio::MIC_RATE)
                    ),
                    None => format!(
                        "mic       live: the host's microphone, heard as it speaks ({} Hz in guest time, taken in while \
                         the phone listens)",
                        ngfxe_part_audio::MIC_RATE
                    ),
                };
                out.push(ReportSection::of("mic", alloc::vec![line]));
            }
            ReportAsk::Coverage => {
                if let Some(c) = self.fab().obs.probe.get().and_then(Probe::coverage) {
                    let mut rows = c.rows().join("\n");
                    rows.push('\n');
                    let mut s = ReportSection::of("coverage", c.lines());
                    s.values = alloc::vec![(String::from("rows"), ReportValue::Text(rows))];
                    out.push(s);
                }
            }
            _ => {}
        }
    }
}

/// The MCU's place among the inspectors.
const MCU_AT: &str = "tiku.mcu";

/// The MCU's translator's inspector.
const MCU_XLAT: InspectorInfo = InspectorInfo {
    at: MCU_AT,
    name: names::MCU_XLAT_REPORT,
    kind: InspectorKind::Report,
    about: "MCU translator: runs, instructions, blocks made, lockstep checks",
};

/// Why the host refused a translator.
const XLAT_REFUSED: InspectorInfo = InspectorInfo {
    at: MCU_AT,
    name: names::XLAT_REFUSED,
    kind: InspectorKind::Report,
    about: "why this system refused a translator: that code is interpreted",
};

/// The DSPs' places among the inspectors, C-DSP first.
const DSP_AT: [&str; 2] = ["tiku.cdsp", "tiku.adsp"];

/// Both DSPs' translators' profile, one file listed at the first: a phone keeps one.
const XLAT_PROFILE: InspectorInfo = InspectorInfo {
    at: DSP_AT[0],
    name: names::XLAT_PROFILE,
    kind: InspectorKind::Profile,
    about: "both DSPs' translators: what they translated, for a later session's warm start",
};

/// The A-DSP on a core of its own, listed once it went out.
const SECOND_CORE: InspectorInfo = InspectorInfo {
    at: DSP_AT[1],
    name: names::SECOND_CORE,
    kind: InspectorKind::Counters,
    about: "the A-DSP on a second core of the host's: how long it ran there",
};

impl Inspect for TikuNode {
    fn inspectors(&self, out: &mut Vec<InspectorInfo>) {
        for (at, a) in DSP_AT.iter().zip(self.dsps.as_deref().into_iter().flatten()) {
            if a.xlat.is_some() {
                out.push(InspectorInfo {
                    at,
                    name: names::XLAT_REPORT,
                    kind: InspectorKind::Report,
                    about: "the DSP's translator: runs, instructions, blocks made",
                });
            }
        }
        if self.dsps.as_deref().is_some_and(|d| d.iter().all(|a| a.xlat.is_some())) {
            out.push(XLAT_PROFILE);
        }
        if self.mcu_xlat.is_some() {
            out.push(MCU_XLAT);
        }
        if self.two_cores_stats().outs != 0 {
            out.push(SECOND_CORE);
        }
        if self.xlat_refused.is_some() {
            out.push(XLAT_REFUSED);
        }
    }

    fn inspect(&self, at: &str, name: &str) -> Option<Inspection> {
        match (at, name) {
            (MCU_AT, names::MCU_XLAT_REPORT) => self.mcu_xlat_report().map(Inspection::Text),
            (MCU_AT, names::XLAT_REFUSED) => self.xlat_refused.clone().map(Inspection::Text),
            (at, names::XLAT_REPORT) => DSP_AT
                .iter()
                .position(|d| *d == at)
                .and_then(|k| {
                    let mut text = self.dsp_xlat_report(k)?;
                    // the A-DSP's core of its own, the last of the two: what it did
                    for l in (k == 1).then(|| self.two_cores_lines()).into_iter().flatten() {
                        text.push('\n');
                        text.push_str(&l);
                    }
                    Some(text)
                })
                .map(Inspection::Text),
            (at, names::XLAT_PROFILE) if at == XLAT_PROFILE.at => self.dsp_xlat_profile().map(Inspection::Bytes),
            (at, names::SECOND_CORE) if at == SECOND_CORE.at => {
                let s = self.two_cores_stats();
                (s.outs != 0).then(|| {
                    let ms = s.steps_out * 1000 / crate::TIME_BASE.step_hz();
                    Inspection::Counters(alloc::vec![(names::SECOND_CORE_MS, ms)])
                })
            }
            _ => None,
        }
    }

    /// The DR4T bus trace (`--trace`): its bytes since the last drain, the header first, and its records.
    fn drain_trace(&mut self, name: &str, out: &mut Vec<u8>) -> Option<TraceCounts> {
        if name != names::BUS_TRACE {
            return None;
        }
        let f = self.fab_mut();
        f.take_trace();
        let w = f.dr4t.as_mut()?;
        out.extend_from_slice(&w.take_bytes());
        Some(TraceCounts {
            records: w.records(),
            ..TraceCounts::default()
        })
    }

    fn trace_counts(&self, name: &str) -> Option<TraceCounts> {
        let w = self.fab().dr4t.as_ref().filter(|_| name == names::BUS_TRACE)?;
        Some(TraceCounts {
            records: w.records(),
            ..TraceCounts::default()
        })
    }
}
