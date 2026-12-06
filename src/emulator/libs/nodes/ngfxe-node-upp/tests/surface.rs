// SPDX-License-Identifier: MPL-2.0

//! The UPP node's side of the user's surface (`PhoneIo`), on a node built from each registered board on a blank die.

mod support;

use ngfxe_emu_core::inspect::{Inspect, Inspection, InspectorKind, names};
use ngfxe_emu_core::surface::{
    CameraScene, LightKind, PhoneIo, PortKind, ReportAsk, SoundStream, SurfaceParts, Switch, Tone, Vibra,
};
use ngfxe_node_upp::UppNode;
use ngfxe_node_upp::inspect::Insides as _;
use ngfxe_pmic_uem::mode;

const BOARDS: [&str; 2] = ["rh20-0901", "rm37"];
const ENTRY: u32 = 0x0100_0100;

/// The node's lights: each one's name, kind, level and colour.
fn lights(n: &UppNode) -> Vec<(&'static str, LightKind, u8, Option<[u8; 3]>)> {
    let mut out = Vec::new();
    n.lights(&mut out);
    out.iter().map(|l| (l.id, l.kind, l.level, l.rgb)).collect()
}

/// The node answers every scalar part it declares and declares every part it answers, including every panel and
/// network part. Its streams are lists with formats.
#[test]
fn the_node_answers_every_part_it_declares() {
    let panel_and_network = SurfaceParts::POWERED
        .with(SurfaceParts::TONE)
        .with(SurfaceParts::VIBRA)
        .with(SurfaceParts::SUPPLY)
        .with(SurfaceParts::HEADSET)
        .with(SurfaceParts::SIM)
        .with(SurfaceParts::NETWORK);
    for board in BOARDS {
        let n = support::node(board, ENTRY);
        let a = n.answers();
        assert_eq!(a, SurfaceParts::of(&n), "{board}: what it declares is what it answers");
        assert!(a.has(panel_and_network), "{board}");
        // the streams: the mixer's sound, the speech codec's microphone, the camera where fitted
        assert_eq!(
            (n.sounds(), n.sound(0), n.sound(1)),
            (
                1,
                Some(SoundStream {
                    name: "mix",
                    rate: 16_000,
                    channels: 1
                }),
                None
            ),
            "{board}"
        );
        let mic = n.microphone(0).map(|m| (m.name, m.rate, m.channels));
        assert_eq!(
            (n.microphones(), mic, n.microphone(1)),
            (1, Some(("mic", 8_000, 1)), None),
            "{board}"
        );
        let fitted = support::facts(board).camera.is_some();
        assert_eq!(n.cameras(), usize::from(fitted), "{board}");
        assert_eq!(
            n.camera(0)
                .is_some_and(|c| c.name == "camera" && c.width > 0 && c.height > 0),
            fitted,
            "{board}"
        );
        assert!(n.camera(1).is_none(), "{board}");
        // the board's only node: no part is answered twice
        assert_eq!(SurfaceParts::twice(&[a]), None, "{board}");
    }
}

/// The lights are the display's and the keypad's, each at the percent the outputs binding lights its LEDs. The power,
/// vibra and tone are separate panel parts; the tone's pitch is the mixer's inspector (`upp.audio`'s `sound.pitch`),
/// not a surface part.
#[test]
fn the_lights_are_a_list_of_two_with_the_bindings_percents() {
    for board in BOARDS {
        let mut n = support::node(board, ENTRY);
        // dark at power-on: the display's light, then the keypad's
        assert_eq!(
            lights(&n),
            [
                ("display", LightKind::Display, 0, None),
                ("keypad", LightKind::Keypad, 0, None)
            ],
            "{board}"
        );
        // the firmware's words on the power chip: light outputs full on, vibra at level 6
        {
            let f = n.fab_mut();
            let u = f.devs_mut().uem_mut();
            u.power_mode = mode::PWR_ON;
            u.reg[0x0F] = 0x00;
            u.reg[0x10] = 0x0083;
            u.reg[0x11] = (6 << 4) | 0x0A;
            f.uem_output();
        }
        let s = {
            let d = n.fab().devs();
            d.outputs().status(d.audio())
        };
        assert_eq!((s.display_light, s.keypad_light), (100, 100), "{board}");
        assert_eq!(
            lights(&n),
            [
                ("display", LightKind::Display, s.display_light, None),
                ("keypad", LightKind::Keypad, s.keypad_light, None)
            ],
            "{board}"
        );
        // the outputs' other parts: the binding's power, vibra and tone
        let p = n.panel();
        assert_eq!(p.powered, Some(s.powered), "{board}");
        assert_eq!(p.vibra, Some(Vibra { on: true, level: 6 }), "{board}");
        assert_eq!(p.tone, Some(Tone { on: s.sound }), "{board}");
        // the tone's pitch is the mixer's inspector, at its audio block
        assert_eq!(
            n.inspect("audio", names::SOUND_PITCH),
            Some(Inspection::Counters(vec![(names::PITCH_HZ, u64::from(s.sound_hz))])),
            "{board}"
        );
        let mut listed = Vec::new();
        n.inspectors(&mut listed);
        assert_eq!(
            listed.first().map(|i| (i.at, i.name, i.kind)),
            Some(("audio", names::SOUND_PITCH, InspectorKind::Counters)),
            "{board}"
        );
        // the two lights' edges, at their step, drained once
        let step = n.fab().ctx().steps;
        let mut edges = Vec::new();
        n.light_edges(&mut edges);
        let ids: Vec<(u64, &str, u8)> = edges.iter().map(|e| (e.step, e.light, e.level)).collect();
        assert_eq!(ids, [(step, "display", 100), (step, "keypad", 100)], "{board}");
        edges.clear();
        n.light_edges(&mut edges);
        assert!(edges.is_empty(), "{board}");
    }
}

/// The control side: the FBUS cable's port and, where the board fits a transceiver, the IrDA port, both UARTs; the
/// speed switches by name, any other name refused; the RTC and the microphone; the report's parts, `board` … `fold`.
#[test]
fn the_control_side_answers_for_what_the_node_has() {
    for board in BOARDS {
        let mut n = support::node(board, ENTRY);
        let mut ports = Vec::new();
        n.host_ports(&mut ports);
        let kinds: Vec<(&str, PortKind)> = ports.iter().map(|p| (p.name, p.kind)).collect();
        let ir = support::facts(board).ir.is_some();
        assert_eq!(kinds[0], ("fbus", PortKind::Uart), "{board}");
        assert_eq!(kinds.get(1).copied(), ir.then_some(("ir", PortKind::Uart)), "{board}");
        assert_eq!(kinds.len(), 1 + usize::from(ir), "{board}");
        // the FBUS cable takes bytes into the phone's UART; a port past the node's takes none
        assert_eq!(n.port_send(0, &[0x1E; 4]), 4, "{board}");
        assert_eq!(n.port_pending(0), 4, "{board}");
        assert_eq!(n.port_send(7, &[0; 4]), 0, "{board}");
        // every speed switch by its name, and no other
        for s in n.speed_switches() {
            assert!(n.set_speed(s, true), "{board}: {s}");
        }
        assert!(!n.set_speed("warp", true), "{board}");
        assert!(n.set_switch(Switch::RewindTriggers(false)), "{board}");
        // the RTC and the microphone are the node's
        assert!(n.rtc().is_some() && n.microphone(0).is_some_and(|m| !m.live), "{board}");
        assert!(
            n.set_mic_live(0, true) && n.microphone(0).is_some_and(|m| m.live),
            "{board}"
        );
        // a microphone or a camera past the node's list takes nothing
        assert!(!n.set_mic_live(1, true) && !n.mic_push(1, &[0; 4], 480), "{board}");
        assert!(
            !n.set_camera_scene(1, CameraScene::Pattern) && n.camera_reads(1) == 0,
            "{board}"
        );
        // the host's views: the microphone's level; past the lists, none
        assert!(n.mic_level(0) == Some(0) && n.mic_level(1).is_none(), "{board}");
        assert!(!n.camera_preview(1, 8, 8, &mut [0; 192]), "{board}");
        // the report's parts, each under its section name
        let names = |n: &mut UppNode, ask: ReportAsk<'_>| {
            let mut out = Vec::new();
            n.report(&ask, &mut out);
            out.iter().map(|s| s.name).collect::<Vec<_>>()
        };
        let built = ReportAsk::Built {
            jedec: [0, 0, 0],
            jedec_given: false,
            scene: "pattern",
        };
        assert_eq!(names(&mut n, built), ["board"], "{board}");
        assert_eq!(names(&mut n, ReportAsk::Sim), ["sim"], "{board}");
        assert_eq!(names(&mut n, ReportAsk::TraceWindow), ["osmo"], "{board}");
        assert_eq!(names(&mut n, ReportAsk::Outputs), ["outputs", "audio"], "{board}");
        assert_eq!(
            names(&mut n, ReportAsk::Run { top: 40 }),
            ["steps", "upp8m", "camera", "dsp", "vnet", "mdi", "bootrom", "lcd"],
            "{board}"
        );
        assert_eq!(names(&mut n, ReportAsk::Folds), ["fold"], "{board}");
        assert!(
            names(&mut n, ReportAsk::Coverage).is_empty(),
            "{board}: no one asked for the table"
        );
    }
}

/// The chipset and run reports print the watchdog kind and the interrupt delivery the node was built with.
#[test]
fn the_reports_say_the_switches_the_node_was_built_with() {
    let lines = |n: &mut UppNode, ask: ReportAsk<'_>| {
        let mut out = Vec::new();
        n.report(&ask, &mut out);
        out.into_iter().flat_map(|s| s.lines).collect::<Vec<_>>()
    };
    let run = ReportAsk::Run { top: 40 };
    let bf = support::facts(BOARDS[0]);
    for (wdt_strict, irq_deliver) in [(true, true), (false, false), (true, false), (false, true)] {
        let mut o = ngfxe_node_upp::config::UppOptions {
            irq_deliver,
            ..Default::default()
        };
        o.run.wdt_strict = wdt_strict;
        let mut n = support::node_from(&bf, &o, ENTRY);
        let chipset = lines(&mut n, ReportAsk::Chipset);
        assert_eq!(
            chipset[1],
            if wdt_strict {
                "watchdog  strict -- a starvation latches power off"
            } else {
                "watchdog  PERMISSIVE [debug] -- a starvation is counted and re-armed (--wdt-permissive)"
            },
            "{chipset:?}"
        );
        assert_eq!(chipset[2] == "irq       delivery ON", irq_deliver, "{chipset:?}");
        assert_eq!(
            chipset[2] == "irq       delivery OFF (--no-irq-deliver)",
            !irq_deliver,
            "{chipset:?}"
        );
        let end = lines(&mut n, run);
        let wdog = end
            .iter()
            .find(|l| l.starts_with("uem-wdog"))
            .expect("the watchdog's line");
        assert!(
            wdog.ends_with(if wdt_strict { "(strict)" } else { "(permissive)" }),
            "{wdog}"
        );
        assert_eq!(
            end.iter().any(|l| l.starts_with("irq       vector[0x38]")),
            irq_deliver,
            "{end:?}"
        );
    }
}
