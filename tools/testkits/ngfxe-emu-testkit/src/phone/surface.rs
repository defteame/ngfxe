// SPDX-License-Identifier: MPL-2.0

//! The user's surface and the inspectors: `impl PhoneIo` (the inputs, the parts it answers, the panel, the lights, the
//! displays), the cover's display (`impl FrameSource`) and `impl Inspect` (its RAM, its registers, its counters).

use super::*;

/// The toy's part of the user's surface: its display when it has its face; whether its outputs have power, its vibra
/// and its display's light when it has its outputs; its rails, its cell and its charge light when it has its supply;
/// no tone, no headset, no SIM, no network, no media, no camera.
impl PhoneIo for ToyPhone {
    /// The toy's inputs, each where the toy has its surface ([`Surfaces`]): the power key and the charger with the
    /// supply; the digits, the lid, the wheel, the glass and the card slot with the face. A key's edge prints no line;
    /// the charger says where it went.
    fn input(&mut self, input: &Input) -> Applied {
        let (face, supply) = (self.surfaces.face, self.surfaces.supply);
        let done = Applied::Done { line: None };
        match *input {
            Input::Key { id, down } if is_key(u32::from(id)) => {
                if (u32::from(id) == key::POWER && !supply) || (u32::from(id) != key::POWER && !face) {
                    return Applied::Unsupported;
                }
                self.press(u32::from(id), down);
                done
            }
            Input::Plug { id, how } if supply && u32::from(id) == key::CHARGER => {
                let now = self.controls.charger;
                let to = match how {
                    PlugHow::Edge(level) => level,
                    PlugHow::Toggle => !now,
                    PlugHow::In => true,
                    PlugHow::Out => false,
                };
                if to == now && !matches!(how, PlugHow::Edge(_)) {
                    return Applied::Nothing;
                }
                self.controls.charger = to;
                if to != now {
                    self.light_edge(CHARGE_LIGHT, true, if to { 100 } else { 0 });
                }
                Applied::Done {
                    line: Some(format!("toy       charger {}", if to { "in" } else { "out" })),
                }
            }
            Input::Switch { id, position } if face && id == control::LID => {
                self.controls.lid = position;
                done
            }
            Input::Step { id, detents } if face && id == control::WHEEL => {
                self.controls.wheel += i32::from(detents);
                done
            }
            Input::Pointer {
                surface,
                contact: 0,
                x,
                y,
                down,
            } if face && surface == control::GLASS && x < VIEW.cols && y < VIEW.rows => {
                self.controls.pointer = down.then_some((x, y));
                done
            }
            Input::Medium { slot, present } if face && slot == control::CARD => {
                if self.controls.card == present {
                    return Applied::Nothing;
                }
                self.controls.card = present;
                done
            }
            _ => Applied::Unsupported,
        }
    }

    /// Whether its outputs have power and the vibra with its outputs, the supply with its supply.
    fn answers(&self) -> SurfaceParts {
        let outputs = if self.surfaces.outputs {
            SurfaceParts::POWERED.with(SurfaceParts::VIBRA)
        } else {
            SurfaceParts::NONE
        };
        if self.surfaces.supply {
            outputs.with(SurfaceParts::SUPPLY)
        } else {
            outputs
        }
    }

    fn panel(&self) -> Panel {
        let p = &self.devs.power;
        // the toy buzzes while it powers up
        let buzz = p.mode == MODE_UP;
        Panel {
            powered: self.surfaces.outputs.then_some(p.on),
            tone: None,
            vibra: self.surfaces.outputs.then_some(Vibra {
                on: buzz,
                level: if buzz { BUZZ_LEVEL } else { 0 },
            }),
            supply: self.surfaces.supply.then_some(Supply {
                rails: p.on,
                battery_mv: CELL_MV,
                ..Supply::default()
            }),
            headset: None,
            sim: None,
            accessory: None,
            usb: None,
            telephone: None,
            display_asleep: None,
        }
    }

    /// Its lights: the display's, full while the toy is on, with its outputs; the charge light, red, lit while the
    /// charger is in, with its supply.
    fn lights(&self, out: &mut Vec<Light>) {
        if self.surfaces.outputs {
            out.push(Light {
                id: DISPLAY_LIGHT,
                kind: LightKind::Display,
                level: if self.devs.power.on { 100 } else { 0 },
                rgb: None,
            });
        }
        if self.surfaces.supply {
            out.push(Light {
                id: CHARGE_LIGHT,
                kind: LightKind::Signal,
                level: if self.controls.charger { 100 } else { 0 },
                rgb: Some(CHARGE_RGB),
            });
        }
    }

    /// The changes of its lights since the last drain, oldest first: the display's light at each switch-off and
    /// power-on, the charge light whenever the charger moved.
    fn light_edges(&mut self, out: &mut Vec<LightEdge>) {
        out.append(&mut self.light_edges);
    }

    /// Two with its face: the glass, then the cover's ([`COVER`]).
    fn displays(&self) -> usize {
        2 * usize::from(self.surfaces.face)
    }

    fn display(&self, i: usize) -> Option<&dyn FrameSource> {
        match i {
            0 if self.surfaces.face => Some(&self.devs.lcdif.lcd as &dyn FrameSource),
            1 if self.surfaces.face => Some(self as &dyn FrameSource),
            _ => None,
        }
    }
}

/// **The cover's display** (the toy's second, [`COVER`]): how many key events the keypad has queued, as a white bar
/// across the strip (one column an event, at most its width) on black. Its picture is worked out from the toy's state
/// whenever it is read — nothing of it is saved — and its generation is the count it shows.
impl FrameSource for ToyPhone {
    fn size(&self) -> (u16, u16) {
        COVER
    }
    fn generation(&self) -> u64 {
        u64::from(self.devs.keypad.n_events)
    }
    fn format(&self) -> PixelFormat {
        PixelFormat::Rgb444
    }
    fn rgb888(&self, out: &mut [u8]) -> bool {
        let (w, h) = (usize::from(COVER.0), usize::from(COVER.1));
        if out.len() < w * h * 3 {
            return false;
        }
        let lit = (self.devs.keypad.n_events as usize).min(w);
        for (i, px) in out[..w * h * 3].chunks_exact_mut(3).enumerate() {
            px.fill(if i % w < lit { 0xFF } else { 0 });
        }
        true
    }
}

impl Inspect for ToyPhone {
    fn inspectors(&self, out: &mut Vec<InspectorInfo>) {
        out.extend_from_slice(&INSPECTORS);
    }

    fn inspect(&self, at: &str, name: &str) -> Option<Inspection> {
        let c = &self.cpu;
        let p = &self.devs.power;
        match (at, name) {
            ("ram", "memory") => Some(Inspection::Memory {
                base: u64::from(RAM),
                bytes: self.ram().to_vec(),
            }),
            ("cpu", "registers") => Some(Inspection::Registers(vec![
                Register {
                    name: "task",
                    bits: 8,
                    value: u64::from(c.task),
                },
                Register {
                    name: "word",
                    bits: 32,
                    value: u64::from(c.i),
                },
                Register {
                    name: "places",
                    bits: 32,
                    value: u64::from(c.places),
                },
            ])),
            ("toy", "counters") => Some(Inspection::Counters(vec![
                ("key events", u64::from(self.devs.keypad.n_events)),
                ("keys lost", u64::from(self.devs.keypad.n_lost)),
                ("switch-offs", u64::from(p.n_off)),
                ("power-ups", u64::from(p.n_on)),
                ("timer ticks", u64::from(self.devs.timer.fired)),
                ("instructions", c.retired),
            ])),
            _ => None,
        }
    }
}
