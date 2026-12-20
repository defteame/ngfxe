// SPDX-License-Identifier: MPL-2.0

//! Landmarks: the firmware addresses the signature resolver found (`docs/formats/signatures.md`), as plain data.
//! `ngfxe-fw-mcu` resolves them over the image (`sig::SigSet::resolve_all`) and the caller turns the results into
//! [`Landmarks`], so this crate does not depend on the tools track. The panic interception binds two of them; the
//! runner prints the `landmarks` line.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

/// One landmark's outcome, by name.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct Landmark {
    /// Its name (`assert_fail`, `hw_reset_generate`, …).
    pub name: String,
    /// The resolved value (an address or a literal), or `None` for a miss or an ambiguous match.
    pub value: Option<u32>,
}

/// A resolved signature set.
#[derive(Clone, PartialEq, Eq, Hash, Debug, Default)]
pub struct Landmarks {
    /// Every landmark of the set, in file order.
    pub entries: Vec<Landmark>,
}

impl Landmarks {
    /// How many resolved.
    #[must_use]
    pub fn resolved(&self) -> u32 {
        self.entries.iter().filter(|e| e.value.is_some()).count() as u32
    }

    /// How many the set names.
    #[must_use]
    pub fn total(&self) -> u32 {
        self.entries.len() as u32
    }

    /// The value of `name` when it resolved.
    #[must_use]
    pub fn value(&self, name: &str) -> Option<u32> {
        self.entries.iter().find(|e| e.name == name).and_then(|e| e.value)
    }
}

/// Where the run's landmarks came from (`--signatures`), for the runner's line.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub enum LandmarkSource {
    /// A set was loaded and resolved.
    Resolved(Landmarks),
    /// `--signatures` named a file that did not load: the loader's reason.
    Unavailable(String),
    /// No `--signatures`; the firmware pairing's own set, if it names one.
    NotGiven {
        /// The set the firmware's pairing names, informational.
        firmware_set: Option<String>,
    },
}

impl LandmarkSource {
    /// The landmarks the panic interception binds to (none unless resolved).
    #[must_use]
    pub fn landmarks(&self) -> Option<&Landmarks> {
        match self {
            LandmarkSource::Resolved(l) => Some(l),
            _ => None,
        }
    }

    /// The runner's `landmarks` line (stdout, not under `--quiet`); `assert_va` and `reset_va` are the addresses the
    /// panic interception bound ([`crate::panic::Panic::assert_va`]).
    #[must_use]
    pub fn line(&self, assert_va: u32, reset_va: u32) -> String {
        self.line_bound(&[("assert_fail", assert_va), ("hw_reset_generate", reset_va)])
    }

    /// The runner's `landmarks` line for a node that bound `bound`, each landmark it binds by name with its address (0:
    /// unbound): the panic interception's two ([`LandmarkSource::line`]), or another instrument's (the ISA tap's,
    /// [`crate::isa`]).
    #[must_use]
    pub fn line_bound(&self, bound: &[(&str, u32)]) -> String {
        match self {
            LandmarkSource::Resolved(l) => {
                let mut s = format!("landmarks {}/{} resolved ", l.resolved(), l.total());
                for (name, va) in bound {
                    s.push_str(&format!(" {name}=0x{va:08X}"));
                }
                s
            }
            LandmarkSource::Unavailable(why) => {
                format!("landmarks UNAVAILABLE ({why}) -- panic interception is OFF")
            }
            LandmarkSource::NotGiven { firmware_set } => format!(
                "landmarks none (--signatures not given{}{}) -- panic interception OFF",
                if firmware_set.is_some() {
                    "; this firmware's: "
                } else {
                    ""
                },
                firmware_set.as_deref().unwrap_or("")
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set() -> Landmarks {
        Landmarks {
            entries: alloc::vec![
                Landmark {
                    name: "assert_fail".into(),
                    value: Some(0x0135_C00F),
                },
                Landmark {
                    name: "cbus_ready".into(),
                    value: None,
                },
                Landmark {
                    name: "hw_reset_generate".into(),
                    value: Some(0x0134_CF3C),
                },
            ],
        }
    }

    #[test]
    fn counts_and_values() {
        let l = set();
        assert_eq!((l.resolved(), l.total()), (2, 3));
        assert_eq!(l.value("hw_reset_generate"), Some(0x0134_CF3C));
        assert_eq!(l.value("cbus_ready"), None);
        assert_eq!(l.value("nope"), None);
    }

    /// A node's own landmarks print by their names.
    #[test]
    fn a_node_s_bound_landmarks_print_by_name() {
        assert_eq!(
            LandmarkSource::Resolved(set()).line_bound(&[("isa_down", 0x5289_8FDC), ("isa_up", 0x5042_6E74)]),
            "landmarks 2/3 resolved  isa_down=0x52898FDC isa_up=0x50426E74"
        );
        assert_eq!(
            LandmarkSource::Resolved(set())
                .line_bound(&[("assert_fail", 0x0135_C00E), ("hw_reset_generate", 0x0134_CF3C)]),
            LandmarkSource::Resolved(set()).line(0x0135_C00E, 0x0134_CF3C)
        );
    }

    #[test]
    fn the_lines_are_the_recorded_ones() {
        assert_eq!(
            LandmarkSource::Resolved(set()).line(0x0135_C00E, 0x0134_CF3C),
            "landmarks 2/3 resolved  assert_fail=0x0135C00E hw_reset_generate=0x0134CF3C"
        );
        assert_eq!(
            LandmarkSource::Unavailable("cannot read x.toml".into()).line(0, 0),
            "landmarks UNAVAILABLE (cannot read x.toml) -- panic interception is OFF"
        );
        assert_eq!(
            LandmarkSource::NotGiven { firmware_set: None }.line(0, 0),
            "landmarks none (--signatures not given) -- panic interception OFF"
        );
        assert_eq!(
            LandmarkSource::NotGiven {
                firmware_set: Some("data/signatures/board.toml".into())
            }
            .line(0, 0),
            "landmarks none (--signatures not given; this firmware's: data/signatures/board.toml) -- panic \
             interception OFF"
        );
    }
}
