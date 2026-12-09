// SPDX-License-Identifier: MPL-2.0

//! The node's part of the user's surface and its inspectors: its display (the panel on the display port), its keys
//! (`crate::keys`) and its sound, the mixer's only stream (`crate::codec`). A run reads its media (the NOR, then the
//! NAND's array), its report (the run's counts, `--watch-pc`'s capture, the probes' tables, the folds, the coverage
//! table and the sound's: the codec interface, the mixer, the fold) and the DR4T bus trace (`--trace`). The instruction
//! trace (`--lstrace`, LST1) and the MDI transcript are the UPP node's; `ngfxe run` refuses them for a TIKU image.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use ngfxe_emu_core::inspect::{Inspect, Inspection, InspectorInfo, TraceCounts, names};
use ngfxe_emu_core::surface::{
    Applied, FrameSource, HostPort, Input, Light, MediaView, Panel, PhoneIo, PortKind, ReportAsk, ReportSection,
    ReportValue, SoundStream, SurfaceParts,
};
use ngfxe_emu_instruments::probe::Probe;

use crate::{NAND_SLOT, NOR_SLOT, TikuNode};

/// The node's only sound stream, the mixer's (`crate::codec`).
pub(crate) const SOUND: &str = "sound";

/// The FBUS cable's host port (port 0): ACCIF's UART, the 2G body's, as the UPP node's.
pub(crate) const FBUS_PORT: &str = "fbus";

impl TikuNode {
    /// The run's counts, the `steps` section's lines: the core's, the ROM's entries and the second flash's.
    fn steps_lines(&self) -> Vec<String> {
        let f = self.fab();
        let c = self.core().counts();
        let mut lines = alloc::vec![
            format!(
                "steps     {} step(s), {} instruction(s), irq {} fiq {} swi {} undef {} pabt {} dabt {}",
                f.cx.steps, c.steps, c.irq, c.fiq, c.swi, c.undef, c.pabt, c.dabt
            ),
            format!(
                "nand      {} command(s), {} not modelled",
                f.d.nand.n_commands, f.d.nand.n_unmodelled
            ),
        ];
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
        // the radio: MFI's paths, the RF die, the cell's air, the wires
        let _ = f.d.mfi.rx.report(&mut part);
        let _ = f.d.mfi.fsm.report(&mut part);
        let _ = f.d.mfi.tx.report(&mut part);
        let _ = f.d.radio.report(&mut part);
        let _ = f.d.dbus.report(&mut part);
        lines.extend(part.lines().map(String::from));
        lines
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

    /// A key of the board's set moved (`crate::keys`); any other input is unsupported.
    fn input(&mut self, input: &Input) -> Applied {
        match *input {
            Input::Key { id, down } => self.key_input(id, down),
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
        crate::MEDIA.len()
    }

    /// The NOR die, then the NAND's array ([`crate::MEDIA`]).
    fn medium(&self, i: usize) -> Option<MediaView<'_>> {
        let f = self.fab();
        match i {
            0 => Some(MediaView::new(NOR_SLOT, f.stores.source(f.ids.nor)?)),
            1 => Some(MediaView::new(NAND_SLOT, f.stores.source(f.d.nand.array_store())?)),
            _ => None,
        }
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

    /// One: the mixer's, at `ngfxe-part-audio`'s rate, mono.
    fn sounds(&self) -> usize {
        1
    }

    fn sound(&self, i: usize) -> Option<SoundStream> {
        (i == 0).then_some(SoundStream {
            name: SOUND,
            rate: ngfxe_part_audio::AUDIO_RATE,
            channels: 1,
        })
    }

    /// Renders the mixer up to the node's time.
    fn render_sound(&mut self, stream: usize, sink: &mut dyn FnMut(&[i16])) {
        if stream == 0 {
            let f = self.fab_mut();
            let now = f.cx.now;
            f.d.audio.render(now, |b| sink(b));
        }
    }

    fn sound_samples(&self, stream: usize) -> u64 {
        if stream == 0 { self.fab().d.audio.pos() } else { 0 }
    }

    fn speed_switches(&self) -> &'static [&'static str] {
        &crate::levers::ALL
    }

    fn set_speed(&mut self, name: &str, on: bool) -> bool {
        self.set_lever(name, on)
    }

    /// The outputs' cadence: the call's far end (`crate::sounds`).
    fn tick_outputs(&mut self) {
        self.sounds_tick();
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
        true
    }

    /// The FBUS cable's UART (ACCIF's): the factory's first boot talks to the phone through it.
    fn host_ports(&self, out: &mut Vec<HostPort>) {
        out.push(HostPort {
            name: FBUS_PORT,
            kind: PortKind::Uart,
        });
    }

    fn port_send(&mut self, port: usize, bytes: &[u8]) -> usize {
        match port {
            0 => self.fab_mut().d.accif.host_send(bytes),
            _ => 0,
        }
    }

    fn port_recv(&mut self, port: usize, out: &mut [u8]) -> usize {
        match port {
            0 => self.fab_mut().d.accif.host_recv(out),
            _ => 0,
        }
    }

    fn port_pending(&self, port: usize) -> u32 {
        match port {
            0 => self.fab().d.accif.host_pending(),
            _ => 0,
        }
    }

    fn report(&mut self, ask: &ReportAsk<'_>, out: &mut Vec<ReportSection>) {
        match ask {
            ReportAsk::Run { top } => {
                out.push(ReportSection::of("steps", self.steps_lines()));
                if let Some(w) = self.fab().run.watch_pc_report() {
                    out.push(w.section());
                }
                if let Some(r) = self.fab().obs.probe.get().map(|p| p.report(*top)) {
                    out.extend(r.sections());
                }
            }
            ReportAsk::Folds => out.push(ReportSection::of("fold", self.fab().run.guard.report().collect())),
            // the codec interface and the mixer: the sound the host heard (`crate::codec`)
            ReportAsk::Outputs => {
                let d = &self.fab().d;
                let mut text = String::new();
                let _ = d.codec.report(&mut text);
                let _ = d.audio.report(&mut text);
                let _ = core::fmt::Write::write_fmt(
                    &mut text,
                    format_args!(
                        "stereo    {} pair(s) folded, {} lone word(s) dropped\n",
                        d.stereo.n_pairs, d.stereo.n_lone
                    ),
                );
                out.push(ReportSection::of("audio", text.lines().map(String::from).collect()));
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

impl Inspect for TikuNode {
    fn inspectors(&self, out: &mut Vec<InspectorInfo>) {
        let _ = out;
    }

    fn inspect(&self, at: &str, name: &str) -> Option<Inspection> {
        let _ = (at, name);
        None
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
