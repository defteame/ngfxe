// SPDX-License-Identifier: MPL-2.0

//! The rig held to the command line: each machine `ngfxe_tests::rig::Rig` builds is the machine a session opens from
//! the command line the rig's fields quote, as `ngfxe-args` reads it. A change to what `ngfxe run --dsp lle` builds
//! that the rig does not follow fails here, in every tier.
//!
//! No firmware: the image is a spin program (as `node_audio`'s) on a registered board, and nothing runs a step (fast
//! tier). A spin program has no landmarks, so with or without `--no-landmarks` its line is `landmarks none` and rows
//! that differ by that flag alone are one machine here; `session_landmarks` holds `Rig::landmarks` on the reference
//! dies. The identity list a version-3 machine saves is the session's (its options' hash is taken over the command
//! line's spellings), so the trial gives the rig's machine the session's.

use ngfxe_assembly::Assembled;
use ngfxe_assembly::config::{AirConfig, DspFabricConfig, DspSetup, MemoryMap, VnetCell};
use ngfxe_bts::speech::{Codec, Speech};
use ngfxe_emu_proto::payload::Pcm;
use ngfxe_emu_session::open::dct4::Spec;
use ngfxe_emu_session::{Session, SessionInputs, identity_list};
use ngfxe_emu_state::d4sn;
use ngfxe_emu_state::registry::Framing;
use ngfxe_node_upp::inspect::Insides as _;
use ngfxe_node_upp::lle::one_fabric::DspTiming;
use ngfxe_tests::rig::{Rig, upp_of};
use ngfxe_vnet::Cs;

/// The board the machines are built on (the spin image names none).
const BOARD: &str = "rh20-0901";

/// The spin image, synthesised (the test kit's `synth::mcu::spin`): the span's last byte at +0xFC, `b 0x01001000` at
/// +0x100, `b .` at +0x1000.
fn spin_image() -> Vec<u8> {
    ngfxe_testkit::synth::mcu::spin(0x2000)
}

/// What the microphone hears in the rows that give it one.
fn mic() -> (Vec<i16>, u32) {
    ((0..800).map(|k| (k * 37 % 2001 - 1000) as i16).collect(), 8_000)
}

/// A held machine: what the row is called, `ngfxe run`'s flags, and the rig that claims that command.
struct Held {
    name: &'static str,
    flags: &'static [&'static str],
    /// The rig, made when asked for (one function per row: the rows together are too large for one stack frame).
    rig: fn() -> Rig,
}

/// The rows: the four named rigs, each field of the rig turned from one of them, and the trials' combinations. The
/// DSP's timing given as the node's own (`Rig::timing`) and the transcript's recording (`Rig::transcript`) are not
/// state: a rig with them is held to the command without them (`the radio ladder's`).
fn held() -> Vec<Held> {
    let lle = &["--dsp", "lle", "--net", "off", "--wdt-permissive"];
    let on_air = &["--dsp", "lle", "--wdt-permissive"];
    let row = |name, flags, rig: fn() -> Rig| Held { name, flags, rig };
    vec![
        // --- the four named rigs ------------------------------------------------------------------------------------
        row("ngfxe run, nothing given (Rig::plain)", &["--no-landmarks"], Rig::plain),
        row("LLE mode's trials' machine (Rig::lle)", lle, Rig::lle),
        row(
            "that line under Shadow (Rig::of)",
            &["--dsp", "shadow", "--net", "off", "--wdt-permissive"],
            || Rig::of(DspSetup::Shadow),
        ),
        row(
            "that line under the HLE (Rig::of)",
            &["--dsp", "hle", "--net", "off", "--wdt-permissive"],
            || Rig::of(DspSetup::Hle),
        ),
        row(
            "that line with nothing behind the mailbox (Rig::of)",
            &["--dsp", "null", "--net", "off", "--wdt-permissive"],
            || Rig::of(DspSetup::Null),
        ),
        row("the radio ladder's (Rig::on_air)", on_air, || {
            Rig::on_air(AirConfig::default(), DspTiming::UPP8M)
        }),
        // --- each field, turned from LLE mode's machine --------------------------------------------------------------
        row("strict", &["--dsp", "lle", "--net", "off"], || Rig {
            strict: true,
            ..Rig::lle()
        }),
        row(
            "net: the cell with GPRS",
            &["--dsp", "lle", "--wdt-permissive", "--net", "gprs=1"],
            || Rig {
                net: Some(VnetCell {
                    gprs: true,
                    ..VnetCell::default()
                }),
                ..Rig::lle()
            },
        ),
        row(
            "air: the codec the network assigns",
            &["--dsp", "lle", "--wdt-permissive", "--net", "codec=efr"],
            || Rig {
                net: Some(VnetCell::default()),
                air: AirConfig {
                    codec: Codec::Efr,
                    ..AirConfig::default()
                },
                ..Rig::lle()
            },
        ),
        row(
            "air: the channel's errors and seed",
            &["--dsp", "lle", "--wdt-permissive", "--net", "ber=1000,seed=7"],
            || Rig {
                net: Some(VnetCell::default()),
                air: AirConfig {
                    ber_ppm: 1000,
                    seed: 7,
                    ..AirConfig::default()
                },
                ..Rig::lle()
            },
        ),
        row(
            "air: the far end's speech",
            &["--dsp", "lle", "--wdt-permissive", "--net", "speech=seq"],
            || Rig {
                net: Some(VnetCell::default()),
                air: AirConfig {
                    speech: Speech::Sequence,
                    ..AirConfig::default()
                },
                ..Rig::lle()
            },
        ),
        row(
            "air: the PDCH's coding scheme",
            &["--dsp", "lle", "--wdt-permissive", "--net", "gprs=1,cs=2"],
            || Rig {
                net: Some(VnetCell {
                    gprs: true,
                    ..VnetCell::default()
                }),
                air: AirConfig {
                    cs: Cs::Cs2,
                    ..AirConfig::default()
                },
                ..Rig::lle()
            },
        ),
        row(
            "mic",
            &["--dsp", "lle", "--net", "off", "--wdt-permissive", "--mic", "heard.wav"],
            || Rig {
                mic: Some(mic()),
                ..Rig::lle()
            },
        ),
        row(
            "watch",
            &[
                "--dsp",
                "lle",
                "--net",
                "off",
                "--wdt-permissive",
                "--watch",
                "0x01000100,0x01001000",
                "--watch-max",
                "8",
            ],
            || Rig {
                watch: Some((vec![0x0100_0100, 0x0100_1000], 8)),
                ..Rig::lle()
            },
        ),
        row(
            "quiet",
            &["--dsp", "lle", "--net", "off", "--wdt-permissive", "--quiet"],
            || Rig {
                quiet: true,
                ..Rig::lle()
            },
        ),
        row(
            "landmarks: none",
            &["--dsp", "lle", "--net", "off", "--wdt-permissive", "--no-landmarks"],
            || Rig {
                landmarks: false,
                ..Rig::lle()
            },
        ),
        // --- the trials' other combinations --------------------------------------------------------------------------
        row(
            "the audit's LLE machine",
            &["--dsp", "lle", "--wdt-permissive", "--no-landmarks"],
            || Rig {
                net: Some(VnetCell::default()),
                landmarks: false,
                ..Rig::lle()
            },
        ),
        row(
            "the schedules' and the worlds' machine, the network off",
            &["--dsp", "lle", "--net", "off", "--quiet", "--no-landmarks"],
            || Rig {
                dsp: DspSetup::Lle,
                net: None,
                quiet: true,
                ..Rig::plain()
            },
        ),
        row(
            "the scenarios' machine, without its scripted user",
            &["--dsp", "lle"],
            || Rig {
                strict: true,
                net: Some(VnetCell::default()),
                timing: Some(DspTiming::UPP8M),
                ..Rig::lle()
            },
        ),
        row(
            "Shadow's calibration control",
            &[
                "--dsp",
                "shadow",
                "--net",
                "off",
                "--watch",
                "0x01000100,0x01001000",
                "--watch-max",
                "8",
            ],
            || Rig {
                strict: true,
                watch: Some((vec![0x0100_0100, 0x0100_1000], 8)),
                timing: Some(DspTiming::UPP8M),
                transcript: true,
                ..Rig::of(DspSetup::Shadow)
            },
        ),
        row(
            "the HLE with the microphone",
            &["--dsp", "hle", "--net", "off", "--wdt-permissive", "--mic", "heard.wav"],
            || Rig {
                mic: Some(mic()),
                ..Rig::of(DspSetup::Hle)
            },
        ),
    ]
}

/// The rigs no command line builds, each with why.
fn no_command_line() -> Vec<(&'static str, Rig)> {
    let one_fabric = Some(MemoryMap::OneFabric(DspFabricConfig::default()));
    vec![
        (
            "the one fabric under the HLE (the GPRS rig's menus and control)",
            Rig {
                memory: one_fabric,
                ..Rig::of(DspSetup::Hle)
            },
        ),
        (
            "the one fabric with nothing behind the mailbox (dsp_fabric)",
            Rig {
                dsp: DspSetup::Null,
                memory: one_fabric,
                ..Rig::plain()
            },
        ),
        (
            "the one fabric without the boot window's alias (lle_machine's control)",
            Rig {
                memory: Some(MemoryMap::OneFabric(DspFabricConfig {
                    boot_alias: false,
                    ..DspFabricConfig::default()
                })),
                ..Rig::lle()
            },
        ),
    ]
}

/// What makes two machines one: every section the machine saves, and what the options set that no section holds.
#[derive(Clone, PartialEq, Eq, Debug)]
struct Seen {
    /// Whether a starved watchdog latches power off (the companion's, as the options left it).
    strict: bool,
    /// The `landmarks` line: what resolved, and the two addresses bound.
    landmarks: String,
    /// The pcs watched, a line each (`None`: no probe armed).
    watches: Option<Vec<String>>,
    /// What the microphone hears.
    mic: Vec<i16>,
    /// Whether the network prints its lines.
    net_prints: bool,
    /// Every section the machine saves: its name and bytes, in order.
    sections: Vec<(String, Vec<u8>)>,
}

/// A snapshot file's sections, in order.
fn sections(file: &[u8]) -> Vec<(String, Vec<u8>)> {
    let buf = &file[d4sn::HEADER_BYTES..];
    Framing::new(buf)
        .map(|f| {
            let f = f.expect("a well-framed registry");
            (f.name_lossy(), buf[f.range].to_vec())
        })
        .collect()
}

fn seen(a: &Assembled, file: &[u8]) -> Seen {
    let n = upp_of(a);
    Seen {
        strict: n.fab().devs().uem().destructive_watchdog,
        landmarks: a.landmarks_line(),
        watches: n.probe_report(8).map(|r| r.watches.iter().map(|w| w.line()).collect()),
        mic: n.fab().devs().mic().samples().to_vec(),
        net_prints: ngfxe_tests::rig::vnet(n).lines().host,
        sections: sections(file),
    }
}

/// `ngfxe run IMAGE --board BOARD FLAGS…` as a session: what it holds, and the identity list its machine saves.
fn of_the_command(name: &str, flags: &[&str], image: &[u8]) -> (Seen, Vec<(&'static str, u64)>) {
    // `--no-landmarks` is the front's flag, not the session's: the built-in set not asked for
    let landmarks = !flags.contains(&"--no-landmarks");
    let mut args = vec!["ngfxe run", "spin.img", "--board", BOARD];
    args.extend(flags.iter().copied().filter(|f| *f != "--no-landmarks"));
    let o = ngfxe_args::native::parse_run(args.iter().map(|s| (*s).to_owned()))
        .unwrap_or_else(|e| panic!("{name}: ngfxe run refuses {flags:?}: {e}"));
    let dsp = o.machine.dsp.clone();
    let heard = o.mic.is_some().then(|| {
        let (samples, rate) = mic();
        Ok(Pcm { rate, samples })
    });
    let inputs = SessionInputs {
        image: Some(Ok(image.to_vec())),
        mic: heard,
        builtin_signatures: landmarks,
        ..SessionInputs::default()
    };
    let mut s = Session::open(o, inputs).unwrap_or_else(|e| panic!("{name}: {flags:?} does not open: {:?}", e.lines));
    let (file, _) = s
        .schema()
        .unwrap_or_else(|e| panic!("{name}: the session's machine saves: {e}"));
    let a = s.assembled();
    (seen(a, &file), identity_list(&a.id, &dsp, a.behaviour()))
}

/// The rig's machine on the same image and board, given the session's identity list: what it holds.
fn of_the_rig(name: &str, rig: &Rig, image: &[u8], identity: Vec<(&'static str, u64)>) -> Seen {
    let mut a = rig
        .machine_of(Spec::firmware("spin.img", image), Some(BOARD))
        .unwrap_or_else(|e| panic!("{name}: the rig's machine does not assemble: {e}"));
    a.machine.set_identity(identity);
    let id = a.id;
    let file = a
        .machine
        .snapshot(id)
        .unwrap_or_else(|e| panic!("{name}: the rig's machine saves: {}", e.why));
    seen(&a, &file)
}

/// Where two machines differ.
fn differences(cmd: &Seen, rig: &Seen) -> Vec<String> {
    let mut d = Vec::new();
    if cmd.strict != rig.strict {
        d.push(format!(
            "the strict watchdog: {} against the rig's {}",
            cmd.strict, rig.strict
        ));
    }
    if cmd.landmarks != rig.landmarks {
        d.push(format!(
            "landmarks: `{}` against the rig's `{}`",
            cmd.landmarks, rig.landmarks
        ));
    }
    if cmd.watches != rig.watches {
        d.push(format!(
            "the watches: {:?} against the rig's {:?}",
            cmd.watches, rig.watches
        ));
    }
    if cmd.mic != rig.mic {
        d.push(format!(
            "the microphone: {} samples against the rig's {}",
            cmd.mic.len(),
            rig.mic.len()
        ));
    }
    if cmd.net_prints != rig.net_prints {
        d.push(format!(
            "the network prints: {} against the rig's {}",
            cmd.net_prints, rig.net_prints
        ));
    }
    let names = |s: &Seen| s.sections.iter().map(|x| x.0.clone()).collect::<Vec<_>>();
    if names(cmd) != names(rig) {
        d.push(format!(
            "the sections: {:?} against the rig's {:?}",
            names(cmd),
            names(rig)
        ));
    } else {
        for (c, r) in cmd.sections.iter().zip(&rig.sections) {
            if c.1 != r.1 {
                d.push(format!(
                    "section {}: {} bytes against the rig's {}",
                    c.0,
                    c.1.len(),
                    r.1.len()
                ));
            }
        }
    }
    d
}

/// Each row of [`held`], parsed by `ngfxe_args::native::parse_run` and opened as a session, builds the rig's machine
/// (`Rig::machine_of` on the same image and board). Rows of different command lines build different machines, which
/// shows the comparison sees each field; rows of one command line build one.
#[test]
fn the_rigs_machines_are_the_command_lines() {
    let image = spin_image();
    let rows = held();
    let mut all: Vec<(&'static str, Seen)> = Vec::new();
    for h in &rows {
        let (cmd, identity) = of_the_command(h.name, h.flags, &image);
        let rig = (h.rig)();
        let built = of_the_rig(h.name, &rig, &image, identity);
        let d = differences(&cmd, &built);
        assert!(
            d.is_empty(),
            "{}: `ngfxe run {}` builds another machine than the rig {rig:?}:\n  {}",
            h.name,
            h.flags.join(" "),
            d.join("\n  ")
        );
        all.push((h.name, built));
    }
    // `--no-landmarks` aside: a spin program has no landmarks
    let line = |h: &Held| -> Vec<&str> { h.flags.iter().copied().filter(|f| *f != "--no-landmarks").collect() };
    for (i, (a, sa)) in all.iter().enumerate() {
        for (j, (b, sb)) in all.iter().enumerate().skip(i + 1) {
            if line(&rows[i]) == line(&rows[j]) {
                assert!(
                    sa == sb,
                    "the rows `{a}` and `{b}` are one command line and two machines"
                );
            } else {
                assert!(
                    sa != sb,
                    "the rows `{a}` and `{b}` build one machine: the comparison sees no field between them"
                );
            }
        }
    }
}

/// A memory map `--dsp` does not choose is given at `Rig::memory`, and its machine is no held row's
/// ([`no_command_line`]); the map `--dsp` chooses, given, is the same machine.
#[test]
fn a_rig_no_command_line_builds_says_so() {
    let image = spin_image();
    let rows: Vec<Seen> = held()
        .iter()
        .map(|h| of_the_rig(h.name, &(h.rig)(), &image, Vec::new()))
        .collect();
    for (why, rig) in no_command_line() {
        assert!(
            rig.memory.is_some(),
            "{why}: a map `--dsp` does not choose is given at `Rig::memory`"
        );
        let mine = of_the_rig(why, &rig, &image, Vec::new());
        assert!(
            rows.iter().all(|r| r.sections != mine.sections),
            "{why}: its machine is a held row's -- then a command line builds it"
        );
    }
    // and the map `--dsp` chooses, given, is no other machine: the field is the only way to another map
    for dsp in [DspSetup::Lle, DspSetup::Shadow] {
        let chosen = Rig::of(dsp.clone());
        let given = Rig {
            memory: chosen.memory_asked(),
            ..chosen.clone()
        };
        assert!(given.memory.is_some(), "{dsp:?}: `--dsp` chooses the one fabric");
        assert_eq!(
            of_the_rig("the map chosen", &chosen, &image, Vec::new()),
            of_the_rig("the map given", &given, &image, Vec::new()),
            "{dsp:?}"
        );
    }
    for dsp in [DspSetup::Hle, DspSetup::Null] {
        assert_eq!(Rig::of(dsp.clone()).memory_asked(), None, "{dsp:?}: the node's own map");
    }
}
