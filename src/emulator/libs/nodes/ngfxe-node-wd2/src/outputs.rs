// SPDX-License-Identifier: MPL-2.0

//! The node's lights: the board's list (`ngfxe_desc::light::node_lights`), each as its output of the power chip stands
//! now (`ngfxe_pmic_uem`'s pure readings of its registers), dark while the rails are down. Nothing here is state: every
//! level follows from the power chip's own registers, so a restored machine answers as the saved one did. No change is
//! recorded between reads (`PhoneIo::light_edges`): a reader sees each light as lit when it asks.
//!
//! The 7610's display is lit by DLIGHT's low side ([`Level::DlightLow`]). A light on a pin of the die, or on another
//! output's low side, is refused at the build: no board of the family wires one.

use alloc::format;
use alloc::vec::Vec;

use ngfxe_desc::ResolvedNode;
use ngfxe_desc::companion::uem::LightOutput;
use ngfxe_desc::light::{LightSource, PmicLight, node_lights};
use ngfxe_emu_core::build::NodeRefusal;
use ngfxe_emu_core::surface::{Light, LightKind};
use ngfxe_pmic_uem::Uem;

/// What a light's level follows.
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
enum Level {
    /// An output's own level.
    Output(LightOutput),
    /// DLIGHT's low side: the share of time the output is low ([`Uem::dlight_low`]).
    DlightLow,
}

/// A light of the board on the node: its name, what it is for, its colour, and what its level follows.
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
struct LightRow {
    id: &'static str,
    kind: LightKind,
    rgb: Option<[u8; 3]>,
    level: Level,
}

/// The board's lights on the node, in its list's order. Wiring, not state.
#[derive(Clone, Debug, Default)]
pub(crate) struct Lights(Vec<LightRow>);

impl Lights {
    /// The lights of `n`'s node, each on an output of its power chip.
    ///
    /// # Errors
    ///
    /// [`NodeRefusal`]: a light on a pin of the die, on the low side of an output other than DLIGHT, or on a DLIGHT that
    /// follows its level.
    pub(crate) fn of(n: &ResolvedNode) -> Result<Lights, NodeRefusal> {
        let refused = |id: &str, why: &str| {
            let board = n.board.id;
            NodeRefusal(format!("board {board}: light '{id}' {why}"))
        };
        node_lights(n.node)
            .map(|l| {
                let level = match l.source {
                    LightSource::Output(PmicLight::Uem(LightOutput::DlightLevel)) => {
                        let why = "follows DLIGHT's level, which no board of the WD2 node has";
                        return Err(refused(l.id, why));
                    }
                    LightSource::Output(PmicLight::Uem(o)) => Level::Output(o),
                    LightSource::OutputLow(PmicLight::Uem(LightOutput::Dlight)) => Level::DlightLow,
                    LightSource::OutputLow(o) => {
                        let why = format!("is lit by the low side of {o}, which the WD2 node does not read");
                        return Err(refused(l.id, &why));
                    }
                    LightSource::Pin(_) | LightSource::Gated { .. } => {
                        let why = "is on a pin of the die, which the WD2 node does not drive";
                        return Err(refused(l.id, why));
                    }
                };
                Ok(LightRow {
                    id: l.id,
                    kind: l.kind,
                    rgb: l.rgb,
                    level,
                })
            })
            .collect::<Result<Vec<_>, _>>()
            .map(Lights)
    }

    /// Each light as lit by `uem`'s outputs, dark while the rails are down (`on`).
    pub(crate) fn lit(&self, uem: &Uem, on: bool, out: &mut Vec<Light>) {
        let l = uem.lights();
        out.extend(self.0.iter().map(|r| Light {
            id: r.id,
            kind: r.kind,
            level: match r.level {
                _ if !on => 0,
                Level::Output(LightOutput::Dlight | LightOutput::DlightLevel) => l.dlight,
                Level::Output(LightOutput::Klight | LightOutput::KlightLevel) => l.klight,
                Level::Output(LightOutput::Called1) => l.called1(),
                Level::Output(LightOutput::Called2) => l.called2,
                Level::DlightLow => uem.dlight_low(),
            },
            rgb: r.rgb,
        }));
    }
}

#[cfg(test)]
mod tests {
    use alloc::boxed::Box;

    use ngfxe_desc::light::{Light as Row, LightPin, LightPlace};
    use ngfxe_desc::{Board, ClockGraph, Ev, Fact, Keypad, Node};
    use ngfxe_parts::wd2;
    use ngfxe_pmic_uem::{Backend, uemek};

    use super::*;

    /// A light of a test's board: the display's or the keypad's, on `source`.
    const fn row(id: &'static str, kind: LightKind, source: LightSource) -> Row {
        Row {
            id,
            kind,
            group: id,
            leds: 1,
            rgb: None,
            place: LightPlace::FRONT,
            signals: false,
            source,
            ev: Ev::c("ngfxe:a test's light"),
        }
    }

    /// The node's lights of a board whose WD2 node lists `rows`.
    fn of(rows: Vec<Row>) -> Result<Lights, NodeRefusal> {
        let node: &'static Node = Box::leak(Box::new(Node {
            id: crate::NODE,
            silicon: &wd2::UPP_WD2_V3_2E,
            companions: &[],
            parts: &[],
            links: &[],
            lights: Box::leak(rows.into_boxed_slice()),
        }));
        static CLOCKS: ClockGraph = ClockGraph {
            master_hz: Fact::Unknown("a test's board"),
            clocks: &[],
        };
        let board: &'static Board = Box::leak(Box::new(Board {
            id: "a-test-board",
            title: "a test's board",
            hwid: Fact::Unknown("a test's board"),
            nodes: Box::leak(Box::new([node])),
            links: &[],
            clocks: &CLOCKS,
            bands: Fact::Unknown("a test's board"),
            step_node: node,
            ui_node: node,
            keys: &Keypad::NONE,
            battery: None,
            draw_ma: Fact::Unknown("a test's board"),
            legality: &[],
            bulletins: &[],
            connectors: &[],
            poses: &[],
        }));
        Lights::of(&ResolvedNode::of(board, crate::NODE).expect("its node"))
    }

    const DLIGHT: PmicLight = PmicLight::Uem(LightOutput::Dlight);
    const CALLED1: PmicLight = PmicLight::Uem(LightOutput::Called1);

    /// The 7610's wiring: the display lit by DLIGHT's low side, at the level its second device's register holds and
    /// whatever `DriverR` bit 0 says; the keypad's lights by CALLED1, full while `DriverR` bit 2 is set. The boot
    /// code's values (0xFF, 0x0004) light both at full; both are dark while the rails are down.
    #[test]
    fn the_display_follows_dlight_s_low_side_and_the_keypad_called1() {
        let lights = of(Vec::from([
            row("display", LightKind::Display, LightSource::OutputLow(DLIGHT)),
            row("keypad", LightKind::Keypad, LightSource::Output(CALLED1)),
        ]))
        .expect("the board's lights");
        let mut u = Uem::new(Backend::Uemek, crate::TIME_BASE.step_hz()).expect("a power chip");
        let mut lit = |level: u16, driver: u16, on: bool| {
            u.reg[0x10] = driver;
            u.uemek_mut().expect("the second device").reg[uemek::DLIGHT_LEVEL] = level;
            let mut out = Vec::new();
            lights.lit(&u, on, &mut out);
            let names: Vec<(&str, LightKind)> = out.iter().map(|l| (l.id, l.kind)).collect();
            assert_eq!(names, [("display", LightKind::Display), ("keypad", LightKind::Keypad)]);
            (out[0].level, out[1].level)
        };
        assert_eq!(lit(0x00FF, 0x0004, true), (100, 100), "as the boot code leaves them");
        assert_eq!(lit(0x0080, 0x0000, true), (50, 0), "half the time low");
        assert_eq!(
            lit(0x0000, 0x0005, true),
            (0, 100),
            "never low: dark, its driver's bit set or not"
        );
        assert_eq!(lit(0x00FF, 0x0004, false), (0, 0), "the rails down");
    }

    /// What the node does not read is refused in words: a light on a pin, one a pin gates, and one on another output's
    /// low side.
    #[test]
    fn a_light_the_node_does_not_drive_is_refused() {
        let pin = LightPin::genio(19);
        for (source, why) in [
            (LightSource::Pin(pin), "is on a pin of the die"),
            (LightSource::Gated { pin, output: DLIGHT }, "is on a pin of the die"),
            (LightSource::OutputLow(CALLED1), "is lit by the low side of Called1"),
        ] {
            let e = of(Vec::from([row("display", LightKind::Display, source)])).expect_err("refused");
            assert!(e.0.starts_with("board a-test-board: light 'display' "), "{}", e.0);
            assert!(e.0.contains(why), "{}", e.0);
        }
    }
}
