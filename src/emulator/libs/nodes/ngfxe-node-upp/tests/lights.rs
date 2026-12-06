// SPDX-License-Identifier: MPL-2.0

//! The board's lights in the node (`ngfxe_desc::light`), on nodes built from registered boards on a blank die. The
//! power chip's light registers are written as the firmware writes them, and a program raises GenIO pins through the
//! GenIO block's set register.

mod support;

use ngfxe_emu_core::surface::{Light, LightKind, PhoneIo};
use ngfxe_node_upp::UppNode;
use ngfxe_node_upp::board::BoardFacts;
use ngfxe_node_upp::config::UppOptions;
use ngfxe_node_upp::inspect::Insides as _;
use ngfxe_node_upp::outputs::{LightRow, light};
use ngfxe_pmic_uem::{mode, uemek};
use support::{facts, lay, node_from, reset_cpu, sections_of, step, words};

const ENTRY: u32 = 0x0000_1000;

/// The 3220's board.
const RH37: &str = "rh37-6253";

/// Turns the power chip on with the display light full (DriverR bit 0; on a UEMEK, device 2's `0x09`, written inverted)
/// and the keypad light output KLIGHT at `klight` of 255 (DriverR bit 1), and tells the outputs.
fn light_up(n: &mut UppNode, klight: u16) {
    let f = n.fab_mut();
    let u = f.devs_mut().uem_mut();
    u.power_mode = mode::PWR_ON;
    u.reg[0x10] = 0x0003;
    u.reg[0x0F] = klight;
    if let Some(ek) = u.uemek_mut() {
        ek.reg[uemek::DLIGHT_LEVEL] = 0x00;
    }
    f.uem_output();
}

/// Raises GenIO `pin` from the guest: a program writes its bit to the bank's set register (`PUPGENIOPSRn`), then spins.
fn raise(n: &mut UppNode, pin: u32) {
    let set = [0x0601_0202u32, 0x0601_0206, 0x0601_022C][(pin / 16) as usize];
    lay(
        n,
        ENTRY,
        &words(&[
            0xE59F_0008, // ldr r0, [pc, #8]: the set register
            0xE59F_1008, // ldr r1, [pc, #8]: the pin's bit
            0xE1C0_10B0, // strh r1, [r0]
            0xEAFF_FFFE, // b .
            set,
            1 << (pin % 16),
        ]),
    );
    reset_cpu(n, ENTRY);
    for _ in 0..4 {
        step(n);
    }
}

/// The node's lights as (id, level).
fn levels(n: &UppNode) -> Vec<(&'static str, u8)> {
    let mut l = Vec::new();
    n.lights(&mut l);
    l.iter().map(|l: &Light| (l.id, l.level)).collect()
}

fn level(n: &UppNode, id: &str) -> u8 {
    levels(n)
        .into_iter()
        .find(|(i, _)| *i == id)
        .unwrap_or_else(|| panic!("no light {id}"))
        .1
}

fn built(bf: &BoardFacts) -> UppNode {
    node_from(bf, &UppOptions::default(), 0x0100_0100)
}

/// The 3220's keypad pair follows GenIO 19 behind the display's light: lit with the display only while the pin is high.
/// With its routing alone (no list) it lights with the display whatever the pin.
#[test]
fn the_3220_s_keypad_follows_genio_19_behind_the_display_s_light() {
    let bf = facts(RH37);
    let mut n = built(&bf);
    light_up(&mut n, 0);
    assert_eq!(
        (level(&n, "display"), level(&n, "keypad")),
        (100, 0),
        "the keypad dark, the display lit"
    );
    let s = {
        let d = n.fab().devs();
        d.outputs().status(d.audio())
    };
    assert_eq!((s.display_light, s.keypad_light), (100, 0), "the status the same");
    raise(&mut n, 19);
    assert_eq!(
        (level(&n, "display"), level(&n, "keypad")),
        (100, 100),
        "GenIO 19 high: the keypad lit"
    );
    // the routing alone, no list: the keypad lit with the display whatever the pin
    let mut old = bf.clone();
    old.lights = None;
    let mut o = built(&old);
    light_up(&mut o, 0);
    assert_eq!((level(&o, "display"), level(&o, "keypad")), (100, 100));
}

/// A grip takes its dimmer's level while its pin is high, with its colour; the others stay dark.
#[test]
fn a_grip_takes_its_dimmer_s_level_while_its_pin_is_high() {
    let mut n = built(&facts(RH37));
    light_up(&mut n, 64);
    assert!(
        levels(&n)
            .iter()
            .filter(|(i, _)| i.starts_with("grip."))
            .all(|(_, l)| *l == 0),
        "every pin low: no grip lit"
    );
    raise(&mut n, 11);
    assert_eq!(level(&n, "grip.upper-left.red"), 25, "KLIGHT at 64 of 255");
    let mut l = Vec::new();
    n.lights(&mut l);
    let red = l
        .iter()
        .find(|l| l.id == "grip.upper-left.red")
        .expect("the upper left red");
    assert_eq!((red.kind, red.rgb), (LightKind::Signal, Some([255, 0, 0])));
    assert_eq!(l.len(), 10, "the display's, the keypad's and the eight grip channels");
    assert_eq!(
        levels(&n).iter().filter(|(_, l)| *l != 0).count(),
        2,
        "the display and the one grip"
    );
}

/// A board's light list moves nothing but the `outputs` section.
#[test]
fn a_list_moves_nothing_but_the_outputs() {
    let run = |bf: &BoardFacts| {
        let mut n = built(bf);
        light_up(&mut n, 128);
        raise(&mut n, 11);
        sections_of(&mut n)
    };
    // the 3220 with its list and without: the outputs alone differ (the keypad dark, then the grip's change)
    let bf = facts(RH37);
    let mut none = bf.clone();
    none.lights = None;
    let (a, b) = (run(&bf), run(&none));
    assert_eq!(
        a.iter().map(|(n, _)| n.as_str()).collect::<Vec<_>>(),
        b.iter().map(|(n, _)| n.as_str()).collect::<Vec<_>>()
    );
    let differ: Vec<&str> = a
        .iter()
        .zip(&b)
        .filter(|((_, x), (_, y))| x != y)
        .map(|((n, _), _)| n.as_str())
        .collect();
    assert_eq!(differ, ["outputs"]);
    // a list that says what the routing says: byte for byte the board without one
    let bf = facts("rh20-0901");
    let mut same = bf.clone();
    same.lights = Some(Box::new([
        LightRow::on_output("display", LightKind::Display, light::DLIGHT),
        LightRow::on_output("keypad", LightKind::Keypad, light::DLIGHT),
    ]));
    assert_eq!(run(&same), run(&bf));
}

/// Every registered board's face lists its lights, kinds and colours in the node surface's order, the order their
/// reports reach a page.
#[test]
fn the_face_lists_the_lights_as_the_surface_does() {
    use ngfxe_catalogue::CATALOGUE;
    use ngfxe_catalogue::face::board_face;
    let mut n_boards = 0;
    for b in CATALOGUE.boards() {
        n_boards += 1;
        let face = board_face(&CATALOGUE, b).expect("a face");
        let n = built(&facts(b.id));
        let mut l = Vec::new();
        n.lights(&mut l);
        let surface: Vec<(&str, LightKind, Option<[u8; 3]>)> = l.iter().map(|l| (l.id, l.kind, l.rgb)).collect();
        let listed: Vec<(&str, LightKind, Option<[u8; 3]>)> =
            face.lights.iter().map(|l| (l.id, l.kind, l.rgb)).collect();
        assert_eq!(listed, surface, "{}", b.id);
    }
    assert!(n_boards >= 5, "the registered boards");
}
