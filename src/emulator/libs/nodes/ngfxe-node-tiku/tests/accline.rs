// SPDX-License-Identifier: MPL-2.0

//! The Pop-Port's accessory line on TIKU's node (`ngfxe_node_tiku::accline`): a car kit fitted when the phone is made
//! or put in while it runs, its supply switched through the power chip, its identity read through PUP's engine as
//! 05.50's driver reads it, each event on the driver's interrupt; the section, optional.

mod support;

use ngfxe_emu_core::surface::{Applied, Input, PhoneIo, PlugHow};
use ngfxe_emu_core::{Node, Visitor};
use ngfxe_emu_state::{Registry, SectionSource};
use ngfxe_ip_upp::ctsi::src_lookup;
use ngfxe_ip_upp::pup::accline::{CTRL, EVENTS, RX, TX, ev, mode};
use ngfxe_node_tiku::accline::AccessoryFit;
use ngfxe_node_tiku::{TikuNode, TikuOptions};
use ngfxe_pmic_uem::uemek::{SECOND_DEVICE, VOUT_BIT, VOUT_REG};
use support::phone::{MS, PUP, cbus_write, node, r16, run, w16};

/// A car kit: class 2, type 1, version 1.
const CAR_KIT: AccessoryFit = AccessoryFit {
    id: "car-kit",
    class: 2,
    ty: 1,
    version: 1,
};

/// Its identity registers, 0 to 7 (`ngfxe_part_input::aci::frame`).
const IDENTITY: [u8; 8] = [0x81, 0x02, 0x08, 0x21, 0x55, 0, 0, 0];

/// The engine's interrupt at the CTSI, the last of the fast sources.
const SOURCE: u32 = 11;

fn fitted(fit: AccessoryFit) -> TikuNode {
    let mut n = node(&TikuOptions {
        accessory: Some(fit),
        ..TikuOptions::default()
    });
    run(&mut n, 100);
    n
}

/// The accessory's supply switched by the driver's write to the power chip.
fn supply(n: &mut TikuNode, on: bool) {
    let reg = u8::try_from(VOUT_REG).unwrap();
    cbus_write(n, SECOND_DEVICE, reg, if on { VOUT_BIT } else { 0 });
}

/// Runs until the engine has an event (30 ms at most), clears it, and says which. Two events lie a tenth of a
/// millisecond apart at least, so each is seen alone.
fn event(n: &mut TikuNode) -> u16 {
    const LOOK: u64 = MS / 26;
    for _ in 0..30 * MS / LOOK {
        run(n, LOOK);
        let e = r16(n, PUP + EVENTS);
        if e != 0 {
            w16(n, PUP + EVENTS, e);
            return e;
        }
    }
    0
}

/// The driver's read of the accessory's register `reg`; `None` where nothing answers, which raises no event.
fn read(n: &mut TikuNode, reg: u8) -> Option<u8> {
    w16(n, PUP + CTRL, mode::SEND);
    assert_eq!(event(n), ev::SENT, "ready to send");
    w16(n, PUP + TX, u16::from(reg) << 2);
    assert_eq!(event(n), ev::SENT, "the word sent");
    w16(n, PUP + CTRL, mode::IDLE);
    w16(n, PUP + CTRL, mode::RECEIVE);
    let turn = event(n);
    let v = (turn != 0).then(|| {
        assert_eq!(turn, ev::TURN, "the line turned round");
        assert_eq!(event(n), ev::BYTE, "a byte received");
        let v = r16(n, PUP + RX) as u8;
        assert_eq!(event(n), ev::END, "the answer's end");
        v
    });
    w16(n, PUP + CTRL, mode::IDLE);
    v
}

/// The eight identity registers.
fn identity(n: &mut TikuNode) -> Vec<Option<u8>> {
    (0..8).map(|r| read(n, r)).collect()
}

/// The car kit fitted: silent until the power chip's output powers it, then its identity in its eight registers; the
/// supply off, silent again.
#[test]
fn a_fitted_accessory_is_powered_and_read() {
    let mut n = fitted(CAR_KIT);
    assert_eq!(read(&mut n, 0), None, "no supply");
    supply(&mut n, true);
    run(&mut n, 60 * MS);
    assert_eq!(identity(&mut n), IDENTITY.map(Some));
    supply(&mut n, false);
    assert_eq!(read(&mut n, 0), None, "the supply off");
}

/// An event reaches the driver as the line's fast interrupt.
#[test]
fn an_event_raises_the_line_s_interrupt() {
    let mut n = fitted(CAR_KIT);
    let (group, bit) = src_lookup(SOURCE).unwrap();
    let pending = |n: &TikuNode| n.fab().d.ctsi.ctsi.pending_of(group as usize) & (1 << bit) != 0;
    assert!(!pending(&n));
    w16(&mut n, PUP + CTRL, mode::SEND);
    run(&mut n, 2 * MS);
    assert!(pending(&n));
}

/// Put in and pulled out while the phone runs, on a phone made with the port free; on a phone made without the line it
/// is not supported, and PUP's latches answer at the engine's registers.
#[test]
fn an_accessory_goes_in_and_out_while_the_phone_runs() {
    let mut n = fitted(AccessoryFit::EMPTY);
    supply(&mut n, true);
    assert_eq!(read(&mut n, 0), None, "nothing on the line");
    let word = CAR_KIT.word();
    let put = |n: &mut TikuNode, how| n.input(&Input::Accessory { word, how });
    assert!(matches!(put(&mut n, PlugHow::In), Applied::Done { line: Some(_) }));
    assert_eq!(n.panel().accessory, Some(word));
    run(&mut n, 60 * MS);
    assert_eq!(identity(&mut n), IDENTITY.map(Some));
    assert!(matches!(put(&mut n, PlugHow::In), Applied::Nothing), "in already");
    assert!(matches!(put(&mut n, PlugHow::Out), Applied::Done { line: Some(_) }));
    assert_eq!(n.panel().accessory, None);
    assert_eq!(read(&mut n, 0), None);

    let mut bare = node(&TikuOptions::default());
    run(&mut bare, 100);
    assert!(matches!(put(&mut bare, PlugHow::In), Applied::Unsupported));
    w16(&mut bare, PUP + CTRL, mode::SEND);
    assert_eq!(event(&mut bare), 0, "a latch raises nothing");
    assert_eq!(r16(&mut bare, PUP + CTRL), mode::SEND);
}

/// In a call the phone selects the second microphone input for a headset that names itself \[C:run\]: the host's sound
/// is wanted, and the codec interface has it, with the accessory on the line, and silence with nothing there.
#[test]
fn an_accessory_s_microphone_is_heard_at_the_second_input() {
    use ngfxe_pmic_uem::audio::MIC_SEL;
    use ngfxe_pmic_uem::uemek::{CODEC_MIC, CODEC_REG, CODEC_SOUND, INPUT_REG, INPUT_SHIFT};
    let mut n = fitted(AccessoryFit::EMPTY);
    let (codec, input) = (u8::try_from(CODEC_REG).unwrap(), u8::try_from(INPUT_REG).unwrap());
    cbus_write(&mut n, SECOND_DEVICE, codec, 0x3C15 | CODEC_SOUND | CODEC_MIC);
    cbus_write(&mut n, SECOND_DEVICE, input, 2 << INPUT_SHIFT);
    run(&mut n, MS);
    let sel = |n: &TikuNode| n.fab().d.codec_control() & MIC_SEL;
    assert_eq!(sel(&n), 0, "nothing on the line");
    let word = CAR_KIT.word();
    n.input(&Input::Accessory { word, how: PlugHow::In });
    assert_eq!(sel(&n), 0x0800, "its microphone at 20 dB");
    n.input(&Input::Accessory {
        word,
        how: PlugHow::Out,
    });
    assert_eq!(sel(&n), 0);
}

/// The line taken off HEADINT for the engine and given back (the UEMEK's device 2 register `0x19` bit 10): an edge with
/// an accessory on the line, at the giving back alone; none with nothing on it, and none at a write that leaves the bit.
#[test]
fn the_line_given_back_to_headint_is_an_edge_with_an_accessory_on_it() {
    const TAKEN: u16 = 0x0400;
    /// `UEMID1R`, and HEAD in it.
    const STATUS: u8 = 0x15;
    const HEAD: u16 = 1 << 13;
    let reg = u8::try_from(VOUT_REG).unwrap();
    // the edge since the last time, cleared as the driver clears it
    let edge = |n: &mut TikuNode| {
        let was = n.fab().d.uem.int_raw1 & HEAD != 0;
        cbus_write(n, ngfxe_pmic_uem::CBUS_DEVICE, STATUS, HEAD);
        was
    };
    let mut n = fitted(AccessoryFit::EMPTY);
    // the inputs' events are latched only while it is on
    n.fab_mut().d.uem.power_mode = ngfxe_pmic_uem::mode::PWR_ON;
    let turn = |n: &mut TikuNode| {
        [VOUT_BIT | TAKEN, VOUT_BIT | TAKEN | 0x0040, VOUT_BIT, VOUT_BIT].map(|v| {
            cbus_write(n, SECOND_DEVICE, reg, v);
            edge(n)
        })
    };
    assert_eq!(turn(&mut n), [false; 4], "nothing on the line");
    let word = CAR_KIT.word();
    let how = PlugHow::In;
    assert!(matches!(n.input(&Input::Accessory { word, how }), Applied::Done { .. }));
    assert!(edge(&mut n), "put in");
    assert_eq!(turn(&mut n), [false, false, true, false], "given back");
}

// --- the section -----------------------------------------------------------------------------------------------------

/// The node's sections as a state registry's source, `map` choosing which of the node's are in it.
struct Source<'a> {
    node: &'a mut TikuNode,
    map: Vec<usize>,
}

impl SectionSource for Source<'_> {
    fn visit_section(&mut self, index: usize, v: &mut dyn Visitor) {
        self.node.visit_section(self.map[index], v);
    }
}

/// A registry of `n`'s sections, and the node's indexes of them.
fn registry(n: &TikuNode) -> (Registry, Vec<usize>) {
    let mut r = Registry::new();
    let mut map = Vec::new();
    for (i, d) in n.sections().iter().enumerate() {
        let name = format!("{}", d.name);
        if d.optional {
            r.register_optional(&name, d.version).unwrap();
        } else {
            r.register(&name, d.version).unwrap();
        }
        map.push(i);
    }
    (r, map)
}

/// A phone saved without the line, its supply on, goes on as one with the port free: what is put in then is powered and
/// read. One saved with an accessory on its line goes on with it.
#[test]
fn a_phone_saved_without_the_line_gets_one() {
    let mut old = node(&TikuOptions::default());
    run(&mut old, 100);
    supply(&mut old, true);
    let (r, map) = registry(&old);
    let bytes = r.save(&mut Source { node: &mut old, map }).unwrap();
    let mut n = fitted(AccessoryFit::EMPTY);
    let (r, map) = registry(&n);
    r.load(&mut Source { node: &mut n, map }, &bytes).unwrap();
    n.loaded();
    let word = CAR_KIT.word();
    let how = PlugHow::In;
    assert!(matches!(n.input(&Input::Accessory { word, how }), Applied::Done { .. }));
    run(&mut n, 60 * MS);
    assert_eq!(identity(&mut n), IDENTITY.map(Some));

    let (r, map) = registry(&n);
    let bytes = r.save(&mut Source { node: &mut n, map }).unwrap();
    let mut again = fitted(AccessoryFit::EMPTY);
    let (r, map) = registry(&again);
    r.load(&mut Source { node: &mut again, map }, &bytes).unwrap();
    again.loaded();
    assert_eq!(again.panel().accessory, Some(word));
    assert_eq!(identity(&mut again), IDENTITY.map(Some));
}
