// SPDX-License-Identifier: MPL-2.0

//! The node's front panel and lights, read from its parts as they stand: the power chip's outputs (its light drivers
//! and the vibra, `ngfxe_pmic_uem`'s pure readings of its registers), its charger, headset and SIM inputs, the SIM
//! UART's holder and the mixer. Nothing here is state: every value follows from the parts' own registers and
//! sections, so a restored machine answers as the saved one did.
//!
//! The lights are the board's list (`ngfxe_desc::light::node_lights`: its own, or the display and keypad lights on
//! the outputs its power chip's setup routes them to), each at its output's level while the rails are up. A light on a
//! SoC pin is refused at the build: no board of the family wires one. No change is recorded between reads
//! (`PhoneIo::light_edges`): a reader sees each light as lit when it asks. The vibra's changes are printed as the UPP
//! node prints them ([`VibraLine`]).

use alloc::vec::Vec;

use ngfxe_desc::ResolvedNode;
use ngfxe_desc::companion::uem::LightOutput;
use ngfxe_desc::light::{LightSource, PmicLight, node_lights};
use ngfxe_emu_core::build::NodeRefusal;
use ngfxe_emu_core::surface::{Headset, Light, LightKind, Panel, SimHolder, Supply, SurfaceParts, Tone, Vibra};
use ngfxe_emu_core::{Effects, Stream};
use ngfxe_ip_upp::simif::CardSlot;
use ngfxe_pmic_uem::Uem;

use crate::TikuNode;
use crate::battery::switch;

/// What the node answers of the surface: every part of the panel, and the radio the world's network binds
/// (`TikuNode::network_lent`).
pub(crate) const ANSWERS: SurfaceParts = SurfaceParts::POWERED
    .with(SurfaceParts::TONE)
    .with(SurfaceParts::VIBRA)
    .with(SurfaceParts::SUPPLY)
    .with(SurfaceParts::HEADSET)
    .with(SurfaceParts::SIM)
    .with(SurfaceParts::NETWORK);

/// A light of the board on the node: its name, what it is for, its colour, and the power chip's output it takes its
/// level from.
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub(crate) struct LightRow {
    id: &'static str,
    kind: LightKind,
    rgb: Option<[u8; 3]>,
    output: LightOutput,
}

/// The board's lights on the node, in its list's order. Wiring, not state.
#[derive(Clone, Debug, Default)]
pub(crate) struct Lights(Vec<LightRow>);

impl Lights {
    /// The lights of `n`'s node: each on an output of its power chip.
    ///
    /// # Errors
    ///
    /// [`NodeRefusal`]: a light on a SoC pin, or one its output's low side lights, which this node does not drive, or on
    /// a DLIGHT or KLIGHT that follows its level, which no board of this node has.
    pub(crate) fn of(n: &ResolvedNode) -> Result<Lights, NodeRefusal> {
        node_lights(n.node)
            .map(|l| match l.source {
                LightSource::Output(PmicLight::Uem(output))
                    if !matches!(output, LightOutput::DlightLevel | LightOutput::KlightLevel) =>
                {
                    Ok(LightRow {
                        id: l.id,
                        kind: l.kind,
                        rgb: l.rgb,
                        output,
                    })
                }
                LightSource::OutputLow(o) => Err(NodeRefusal(alloc::format!(
                    "board {}: light '{}' is lit by the low side of {o}, which the TIKU node does not read",
                    n.board.id,
                    l.id
                ))),
                _ => Err(NodeRefusal(alloc::format!(
                    "board {}: light '{}' is on a pin of the die or on a light output's bare level, which the TIKU \
                     node does not drive",
                    n.board.id,
                    l.id
                ))),
            })
            .collect::<Result<Vec<_>, _>>()
            .map(Lights)
    }

    /// Each light as lit by `uem`'s drivers, dark while the rails are down (`on`).
    fn lit(&self, uem: &Uem, on: bool, out: &mut Vec<Light>) {
        let l = uem.lights();
        out.extend(self.0.iter().map(|r| Light {
            id: r.id,
            kind: r.kind,
            level: if on {
                match r.output {
                    LightOutput::Dlight | LightOutput::DlightLevel => l.dlight,
                    LightOutput::Klight | LightOutput::KlightLevel => l.klight,
                    LightOutput::Called1 => l.called1(),
                    LightOutput::Called2 => l.called2,
                }
            } else {
                0
            },
            rgb: r.rgb,
        }));
    }
}

/// The vibra as last printed, for a `VIBRA` line at each change: on (and its level) or off. The host's, not state: a
/// loaded machine takes it from its registers ([`VibraLine::restand`]).
#[derive(Copy, Clone, PartialEq, Eq, Debug, Default)]
pub struct VibraLine {
    on: bool,
    level: u8,
}

impl VibraLine {
    /// The vibra of `uem` as it stands, printed where it changed at step `steps`.
    pub(crate) fn follow(&mut self, uem: &Uem, steps: u64, fx: &mut Effects) {
        let was = *self;
        self.restand(uem);
        if self.on && *self != was {
            fx.print(
                Stream::Stdout,
                format_args!("VIBRA    step {steps}  on, level {}", self.level),
            );
        } else if was.on && !self.on {
            fx.print(Stream::Stdout, format_args!("VIBRA    step {steps}  off"));
        }
    }

    /// The phone goes off at step `steps`, and the vibra with it.
    pub(crate) fn cut(&mut self, steps: u64, fx: &mut Effects) {
        if core::mem::take(&mut self.on) {
            fx.print(Stream::Stdout, format_args!("VIBRA    step {steps}  off"));
        }
    }

    /// The vibra of `uem` as it stands, nothing printed.
    pub(crate) fn restand(&mut self, uem: &Uem) {
        let v = uem.vibra();
        *self = VibraLine {
            on: v.on,
            level: v.level,
        };
    }
}

impl TikuNode {
    /// The front panel as it stands: the rails, the mixer's sound, the power chip's vibra, supply, charger and
    /// headset, and the SIM holder.
    pub(crate) fn panel_now(&self) -> Panel {
        let f = &*self.fab;
        let d = &*f.d;
        let u = &d.uem;
        let v = u.vibra();
        let charger = u.charger_present;
        let charge = u.charge_switch(f.cx.now);
        Panel {
            powered: Some(self.on),
            tone: Some(Tone {
                on: self.on && d.audio.sounding().0,
            }),
            vibra: Some(Vibra {
                on: self.on && v.on,
                level: v.level,
            }),
            supply: Some(Supply {
                rails: self.on,
                charger,
                charging: charger && charge.closed,
                battery_mv: d
                    .pack
                    .millivolts(u.adc_read(ngfxe_pmic_uem::ADC_CH_VBAT), switch(charge)),
                cell_permille: d.pack.cell().map(ngfxe_part_power::Battery::soc_permille),
            }),
            headset: Some(Headset {
                present: u.headset_present,
                hook: u.hook_pressed
                    || d.accline
                        .as_deref()
                        .is_some_and(crate::accline::AccLineFit::button_held),
            }),
            sim: Some(match d.simif.card {
                CardSlot::In => SimHolder::In,
                CardSlot::Out => SimHolder::Out,
                CardSlot::Empty => SimHolder::Empty,
            }),
            accessory: d.accline.as_deref().and_then(crate::accline::AccLineFit::on_line),
            usb: d.usb.fitted().then_some(d.usb.chip.cable),
            telephone: None,
            display_asleep: None,
        }
    }

    /// The board's lights as lit now.
    pub(crate) fn lights_now(&self, out: &mut Vec<Light>) {
        let d = &*self.fab.d;
        d.lights.lit(&d.uem, self.on, out);
    }
}
