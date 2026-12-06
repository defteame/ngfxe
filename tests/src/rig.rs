// SPDX-License-Identifier: MPL-2.0

//! [`Rig`]: the machine `ngfxe run` builds on a die, held to its command line.
//!
//! A rig is a command line, one field per flag. `tests/tests/lle_rig.rs` holds each rig's machine to the one a session
//! opens from the same command line, section for section, so a trial's machine cannot drift from the command its doc
//! quotes.

use ngfxe_assembly::{AnyNode, Assembled, BasicRunner, Request, keypad_of};
use ngfxe_bts::AirConfig;
use ngfxe_digest::fnv::{FNV1A64_OFFSET, fnv1a64};
use ngfxe_emu_core::{Diag, DiagEvent, NodeId, Processor};
use ngfxe_emu_machine::{Fire, Flow, MachineEvent, Runner};
use ngfxe_emu_session::OpenError;
use ngfxe_emu_session::open::dct4::{self, Signatures, Spec};
use ngfxe_emu_session::open::{ProgramAsks, program_asks};
use ngfxe_mdi::mdit::{self, Header, Mode};
use ngfxe_mdi::transcript::Transcript;
use ngfxe_node_upp::UppNode;
use ngfxe_node_upp::config::{DspSetup, MemoryMap};
use ngfxe_node_upp::lle::one_fabric::DspTiming;
use ngfxe_testkit::trial::Failed;
use ngfxe_vnet::{Vnet, VnetCell};

/// Every tested `upp` build whose DSP program runs on the emulated Lead3.
pub fn builds() -> Vec<&'static str> {
    crate::builds().trialled().family("upp").lle().ids()
}

/// The MDI layout a DSP program asks for (`ProgramAsks::mailbox`), checked as the node checks it, else
/// `RINGS_250_250`: where a trial reads the cursors and the frame counter.
#[must_use]
pub fn layout_of(asks: &ProgramAsks) -> ngfxe_mdi::Layout {
    use ngfxe_mdi::Layout;
    asks.mailbox
        .and_then(|m| Layout::of(m.m2d_slots, m.d2m_slots, m.cursors, m.frame_counter, m.window).ok())
        .unwrap_or(Layout::RINGS_250_250)
}

pub use crate::fail;

// --- the machine's rig ----------------------------------------------------------------------------------------------

/// An `ngfxe run` command line, one field per flag, plus settings for the built node. A trial starts from a named rig
/// and sets the fields it differs in: `Rig { strict: true, ..Rig::of(DspSetup::Shadow) }`.
#[derive(Clone, Debug)]
pub struct Rig {
    /// `--dsp` (default `Hle`).
    pub dsp: DspSetup,
    /// A memory map in place of the one `--dsp` chooses ([`Rig::memory_asked`] when `None`); no flag sets it. Trials
    /// use it for the one fabric under the HLE or nothing, or without the boot window's alias.
    pub memory: Option<MemoryMap>,
    /// The strict watchdog (a starved watchdog latches power off); false is `--wdt-permissive`.
    pub strict: bool,
    /// `--net`: the virtual cell (default `VnetCell::default()`); `None` is `--net off`.
    pub net: Option<VnetCell>,
    /// `--net ber= seed= speech= codec= cs=`: the air between the cell and the handset, read only by LLE mode's
    /// burst-level network. Its noise floor is always on.
    pub air: AirConfig,
    /// `--mic FILE`: what the microphone hears, 16-bit mono PCM and its rate.
    pub mic: Option<(Vec<i16>, u32)>,
    /// `--watch PC,…` and `--watch-max N`; `None` keeps the default probes.
    pub watch: Option<(Vec<u32>, u32)>,
    /// `--quiet`: the models' lines are not printed.
    pub quiet: bool,
    /// The built-in landmark set (the firmware's ASSERT and RESET intercepted, the reset's reason printed); false is
    /// `--no-landmarks`.
    pub landmarks: bool,
    /// `--scenario FILE`'s cadence. The trial's runner holds the scenario, so the machine saves no `scenario` section.
    pub scenario: bool,
    /// The DSP's timing on the built node (`None`: `DspTiming::UPP8M`); no flag sets it.
    pub timing: Option<DspTiming>,
    /// `--mdi-transcript FILE`: record the MDI transcript ([`transcript`] reads it back), in the mode [`Rig::mode`].
    pub transcript: bool,
}

impl Rig {
    /// `ngfxe run --no-landmarks`: the HLE on its own map, the default cell, the strict watchdog.
    #[must_use]
    pub fn plain() -> Rig {
        Rig {
            dsp: DspSetup::Hle,
            memory: None,
            strict: true,
            net: Some(VnetCell::default()),
            air: AirConfig::default(),
            mic: None,
            watch: None,
            quiet: false,
            landmarks: false,
            scenario: false,
            timing: None,
            transcript: false,
        }
    }

    /// `ngfxe run --dsp lle --net off --wdt-permissive`: the Lead3 as agent 1 on the one fabric, the MCU's unmodified
    /// boot, the built-in landmark set.
    #[must_use]
    pub fn lle() -> Rig {
        Rig::of(DspSetup::Lle)
    }

    /// `ngfxe run --dsp <dsp> --net off --wdt-permissive`: [`Rig::lle`] in another mode (the HLE on its own map).
    #[must_use]
    pub fn of(dsp: DspSetup) -> Rig {
        Rig {
            dsp,
            strict: false,
            net: None,
            landmarks: true,
            ..Rig::plain()
        }
    }

    /// `ngfxe run --dsp lle --wdt-permissive --mdi-transcript FILE` with the network on (the default cell, GSM900
    /// ARFCN 62, BSIC 13, −62 dBm, on `air`'s channel) and the DSP timing `timing`.
    #[must_use]
    pub fn on_air(air: AirConfig, timing: DspTiming) -> Rig {
        Rig {
            net: Some(VnetCell::default()),
            air,
            timing: Some(timing),
            transcript: true,
            ..Rig::lle()
        }
    }

    /// The memory map asked for when the DSP program asks nothing of its memories: the one given, else the one fabric
    /// for `lle` and `shadow`; `None` keeps the node's default.
    #[must_use]
    pub fn memory_asked(&self) -> Option<MemoryMap> {
        self.memory_for(ProgramAsks::default())
    }

    /// [`Rig::memory_asked`] for a program that asks `asks`.
    #[must_use]
    fn memory_for(&self, asks: ProgramAsks) -> Option<MemoryMap> {
        self.memory
            .or_else(|| self.dsp.runs_own_code().then(|| self.dsp.memory_map(asks.top_bank)))
    }

    /// The MDI transcript header's mode for `dsp` (`Hle` for every DSP behind the mailbox alone).
    #[must_use]
    pub fn mode(&self) -> Mode {
        match self.dsp {
            DspSetup::Shadow => Mode::Shadow,
            DspSetup::Lle => Mode::Lle,
            DspSetup::Hle | DspSetup::Null | DspSetup::Replay(_) => Mode::Hle,
        }
    }

    /// Sets the rig's options on the assembly's request. Trials fill a request only here.
    pub fn fill(&self, req: &mut Request<'_>) {
        // the session's rule for what the DSP program asks (its MDI layout, the top bank whole)
        let fabric = self.dsp.runs_own_code();
        let asks = program_asks(&req.resolved, fabric, req.media.media.first().map(|m| &*m.bytes));
        let o = req.knobs.upp_mut().expect("the UPP node's knobs");
        o.dsp = self.dsp.clone();
        if let Some(map) = self.memory_for(asks) {
            o.memory = map;
        }
        o.mailbox = asks.mailbox;
        o.run.wdt_strict = self.strict;
        o.air = self.air;
        o.mic = self.mic.clone();
        if let Some((pcs, max)) = &self.watch {
            o.run.probes.watch = pcs.clone();
            o.run.probes.watch_max = *max;
        }
        o.run.quiet = self.quiet;
        // the cell, or none; the assembly builds the network
        req.world.cell = self.net;
        req.cadences.scenario = self.scenario;
    }

    /// The rig's machine on what `spec` lays, opened as the session opens it (`ngfxe_emu_session::open::dct4`).
    /// `board` is `--board` for a trial's own program, `None` where the image names its board, as a die does.
    ///
    /// # Errors
    /// The opener's or the assembly's refusal.
    pub fn machine_of(&self, spec: Spec<'_>, board: Option<&str>) -> Result<Box<Assembled>, OpenError> {
        let signatures = Signatures {
            file: None,
            builtin: self.landmarks,
        };
        let mut a = dct4::machine(&spec, board, signatures, |req| self.fill(req))?;
        if let Some(t) = self.timing {
            upp(&mut a).set_dsp_timing(t);
        }
        if self.transcript {
            upp(&mut a).record_mdi_transcript(&Header {
                mode: self.mode(),
                firmware: 0,
            });
        }
        Ok(a)
    }

    /// The rig's machine on the die `image` (`ngfxe run --flash final.nor …`).
    ///
    /// # Errors
    /// The opener's or the assembly's refusal.
    pub fn machine(&self, image: &[u8]) -> Result<Box<Assembled>, OpenError> {
        self.machine_of(Spec::flash("final.nor", image), None)
    }
}

/// What the DSP program of the die `image` asks of the machine's memories, with the one fabric built (`fabric`) or
/// not, by the session's rule (`ngfxe_emu_session::open::program_asks`).
///
/// # Errors
/// The opener's refusal of the image.
pub fn asks(image: &[u8], fabric: bool) -> Result<ProgramAsks, OpenError> {
    let r = dct4::resolve(&Spec::flash("final.nor", image), None)?;
    Ok(program_asks(&r.resolved, fabric, Some(image)))
}

/// The one fabric for a program that asks `asks`: its top bank whole where the program's reset handler copies into
/// it.
#[must_use]
pub fn one_fabric(asks: ProgramAsks) -> MemoryMap {
    DspSetup::Lle.memory_map(asks.top_bank)
}

/// The machine's UPP node. Trials name which node it is only here.
pub fn upp(a: &mut Assembled) -> &mut UppNode {
    a.machine.node_mut(0).upp_mut().unwrap()
}

/// The network the UPP node's radio camps on (held as `ngfxe_bts::Network`).
///
/// # Panics
/// A node handed a network the assembly did not build (no rig builds one).
#[must_use]
pub fn vnet(n: &UppNode) -> &Vnet {
    let net: &dyn core::any::Any = n.network();
    net.downcast_ref().expect("the network the assembly built")
}

/// [`upp`] for a machine not held mutably.
pub fn upp_of(a: &Assembled) -> &UppNode {
    a.machine.nodes()[0].upp().unwrap()
}

/// The machine's D4SN snapshot (version 3 in LLE mode) under the assembly's identities.
///
/// # Errors
/// The machine's refusal.
pub fn snapshot(a: &mut Assembled) -> Result<Vec<u8>, Failed> {
    let id = a.id;
    a.machine.snapshot(id).map_err(fail)
}

/// `BasicRunner` under `--quiet`.
#[must_use]
pub fn runner() -> BasicRunner {
    BasicRunner {
        quiet: true,
        ..BasicRunner::default()
    }
}

/// Reads back the MDI transcript of a rig with [`Rig::transcript`]: appends what was written since the last call to
/// `bytes` and decodes all of it.
///
/// # Errors
/// The transcript does not decode.
pub fn transcript(a: &mut Assembled, bytes: &mut Vec<u8>) -> Result<Transcript, Failed> {
    let _ = upp(a).drain_mdi_transcript(|b| bytes.extend_from_slice(b));
    let (_, t) = mdit::decode(bytes).map_err(|e| fail(format!("{e:?}")))?;
    Ok(t)
}

/// Queues key `name`, pressed at step `at` and released `hold` steps later, as `--keys` does. Trials queue keys only
/// here.
///
/// # Errors
/// The board has no keypad, or no key `name`.
pub fn press(a: &mut Assembled, name: &str, at: u64, hold: u64) -> Result<(), String> {
    let pad = keypad_of(a.resolved.board).ok_or("no keypad")?;
    let id = ngfxe_emu_script::keys::id_of(pad, name).ok_or_else(|| format!("no key {name}"))?;
    for (t, down) in [(at, true), (at + hold, false)] {
        // one event per node the key is wired to
        let events = ngfxe_emu_script::keys::inputs_of(pad, a.surface.nodes(), id, t, down);
        if events.is_empty() {
            return Err(format!("key {name} is wired to no node of the machine"));
        }
        for e in events {
            a.machine.push_input(e);
        }
    }
    Ok(())
}

// --- the receive path's runner ---------------------------------------------------------------------------------------

/// A line the runner keeps.
pub struct Kept {
    /// The step it came at.
    pub step: u64,
    /// Its text.
    pub text: String,
}

/// The receive path's runner: `BasicRunner`, keeping the resets and the lines worth reading, counting the rest.
#[derive(Default)]
pub struct Keeping {
    /// The inner runner.
    pub inner: BasicRunner,
    /// The lines kept.
    pub kept: Vec<Kept>,
    /// The lines dropped.
    pub dropped: u64,
    /// The resets: step and reason.
    pub resets: Vec<(u64, String)>,
}

fn worth_keeping(text: &str) -> bool {
    [
        "RESET",
        "reset",
        "lead3",
        "MDI tap",
        "[nor] DSP",
        "ASSERT",
        "power",
        "LATCH",
    ]
    .iter()
    .any(|p| text.starts_with(p))
}

impl Runner<AnyNode> for Keeping {
    fn fire(&mut self, nodes: &mut [AnyNode], f: &mut Fire<'_>) -> Flow {
        self.inner.fire(nodes, f)
    }

    fn diag(&mut self, _: NodeId, d: &DiagEvent) {
        let text = match &d.diag {
            Diag::Line { text, .. } => text.clone(),
            _ => format!("{d}"),
        };
        if worth_keeping(&text) {
            self.kept.push(Kept { step: d.step, text });
        } else {
            self.dropped += 1;
        }
    }

    fn event(&mut self, e: &MachineEvent<'_>) {
        if let MachineEvent::Reset { step, note } = e {
            let why = note
                .reason
                .map_or_else(String::new, |(r, nm)| format!("reason 0x{r:02X} {}", nm.unwrap_or("")));
            self.resets.push((*step, why));
        }
        self.inner.event(e);
        self.inner.lines.clear();
    }
}

/// The steps the rings' gate reports: the DSP's release and the first sampling that saw `CTSISSSR` bit 0 set ("the
/// rings are ready"). By default in LLE mode the gate holds the whole DSP until the MCU sets that bit.
pub fn gate_steps(a: &mut Assembled) -> (Option<u64>, Option<u64>) {
    upp(a).lle().map_or((None, None), |l| (l.released_at, l.rings_ready_at))
}

// --- the disassembly's numbers and the core's registers -------------------------------------------------------------

/// A number in TI's syntax as the disassembler prints it: `4ACEh`, `0A7Ch`, `8`, `-7D93h` (a 16-bit constant printed
/// signed).
pub fn ti_num(s: &str) -> Option<u32> {
    let s = s.trim();
    let (neg, s) = match s.strip_prefix('-') {
        Some(r) => (true, r),
        None => (false, s),
    };
    let v = match s.strip_suffix('h') {
        Some(h) => u32::from_str_radix(h, 16).ok()?,
        None => s.parse().ok()?,
    };
    Some(if neg { 0x1_0000u32.wrapping_sub(v) & 0xFFFF } else { v })
}

/// The operand of `text` between `pre` and `post`, as a number.
pub fn between(text: &str, pre: &str, post: &str) -> Option<u32> {
    let i = text.find(pre)? + pre.len();
    let j = text[i..].find(post)? + i;
    ti_num(&text[i..j])
}

/// The index of register `name` on the core's debug port.
pub fn reg_index(n: &mut UppNode, name: &str) -> Option<usize> {
    let d = n.lle_mut()?.agent.core_mut().debug();
    (0..d.reg_count()).find(|&i| d.reg_name(i) == name)
}

// --- the batch trials' runner ---------------------------------------------------------------------------------------

/// The batch trials' runner: `BasicRunner`'s cadences, every line folded with its step (FNV-1a-64) and counted, none
/// kept.
pub struct Folding {
    /// The inner runner.
    pub inner: BasicRunner,
    /// FNV-1a-64 over every line and event.
    pub fold: u64,
    /// The lines folded.
    pub lines: u64,
    /// FNV-1a-64 over every sample the mixer rendered, little-endian, with [`Folding::with_sound`]; else the offset
    /// basis.
    pub sound: u64,
}

impl Folding {
    /// A fold on the quiet runner.
    #[must_use]
    pub fn new() -> Folding {
        Folding {
            inner: runner(),
            fold: FNV1A64_OFFSET,
            lines: 0,
            sound: FNV1A64_OFFSET,
        }
    }

    /// A fold of the sound too, each sample dropped once folded.
    #[must_use]
    pub fn with_sound() -> Folding {
        let mut f = Folding::new();
        f.inner.keep_pcm = true;
        f
    }
}

impl Default for Folding {
    fn default() -> Folding {
        Folding::new()
    }
}

impl Runner<AnyNode> for Folding {
    fn fire(&mut self, nodes: &mut [AnyNode], f: &mut Fire<'_>) -> Flow {
        let flow = self.inner.fire(nodes, f);
        for v in self.inner.pcm.drain(..) {
            self.sound = fnv1a64(self.sound, &v.to_le_bytes());
        }
        flow
    }

    fn diag(&mut self, _: NodeId, d: &DiagEvent) {
        self.fold = fnv1a64(self.fold, &d.step.to_le_bytes());
        self.fold = fnv1a64(self.fold, format!("{d}").as_bytes());
        self.lines += 1;
    }

    fn event(&mut self, e: &MachineEvent<'_>) {
        self.fold = fnv1a64(self.fold, format!("{e:?}").as_bytes());
        self.inner.event(e);
        self.inner.lines.clear();
    }
}
