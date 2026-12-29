// SPDX-License-Identifier: MPL-2.0

//! The voice bus to a board's other node: the DSP's serial port makes its frames, a word each way.

use ngfxe_emu_core::LinkItem;
use ngfxe_emu_state::Loader;
use ngfxe_node_upp::board::XbusPins;
use ngfxe_node_upp::xbus::port;

use super::*;

/// `DSPSIODRR`, `DSPSIODXR` and `DSPSIOSPC` as DSP ports.
const P_DRR: u16 = 0x3800;
const P_DXR: u16 = 0x3801;
const P_SPC: u16 = 0x3802;
/// `DSPSIOSPC` with the frame sync the DSP's: the port set up, and started.
const SET_UP: u16 = 0x0028;
const STARTED: u16 = 0x00E8;
/// Steps of a frame at 8 kHz.
const FRAME: u64 = 3_250;

/// A node on a registered board given the lines to another node, the voice bus with them.
fn speaking() -> UppNode {
    joined(true)
}

/// ... with the voice bus if `voice`.
fn joined(voice: bool) -> UppNode {
    let bf = BoardFacts {
        xbus: Some(XbusPins {
            rts: 21,
            cts: 18,
            wake_out: (1, 1),
            wake_in: (1, 3),
            purx: true,
            voice,
        }),
        ..facts(BOARD)
    };
    node(&bf, &lle_options(), false)
}

/// The words the node sent over the voice bus since the last call.
fn said(n: &mut UppNode) -> Vec<LinkItem> {
    let mut out = Vec::new();
    n.take_sends(&mut out);
    out.retain(|(p, _)| *p == port::VOICE);
    out.into_iter().map(|(_, i)| i).collect()
}

/// While the port is started a frame ends every 125 us: the DSP's word leaves, and the far end's of that frame is there
/// to read. A frame no word came for is silence, and a saved node goes on in the middle of a frame.
#[test]
fn the_dsps_serial_port_makes_the_frames_of_the_voice_bus() {
    let mut n = speaking();
    dsp_wr(&mut n, P_SPC, SET_UP);
    let _ = steps(&mut n, 2 * FRAME);
    assert_eq!(said(&mut n), [], "set up, not started");

    dsp_wr(&mut n, P_SPC, STARTED);
    dsp_wr(&mut n, P_DXR, 0x1234);
    n.deliver(port::VOICE, LinkItem::Word(0xFEDC));
    let _ = steps(&mut n, FRAME - 2);
    assert_eq!(
        (said(&mut n), dsp_rd(&mut n, P_DRR)),
        (vec![], 0),
        "the first frame runs"
    );
    let _ = steps(&mut n, 4);
    assert_eq!(said(&mut n), [LinkItem::Word(0x1234)]);
    assert_eq!(dsp_rd(&mut n, P_DRR), 0xFEDC);

    dsp_wr(&mut n, P_DXR, 0x8001);
    let _ = steps(&mut n, FRAME);
    assert_eq!(said(&mut n), [LinkItem::Word(0x8001)]);
    assert_eq!(dsp_rd(&mut n, P_DRR), 0, "nobody spoke");

    n.deliver(port::VOICE, LinkItem::Word(0x0BAD));
    let _ = steps(&mut n, FRAME / 2);
    let mut twin = speaking();
    carry(&mut n, &mut twin);
    for n in [&mut n, &mut twin] {
        let _ = steps(n, FRAME / 2 + 4);
        assert_eq!(said(n), [LinkItem::Word(0x8001)]);
        assert_eq!(dsp_rd(n, P_DRR), 0x0BAD);
    }
    assert_eq!(sections_of(&mut n), sections_of(&mut twin));

    dsp_wr(&mut n, P_SPC, SET_UP);
    let _ = steps(&mut n, 2 * FRAME);
    assert_eq!(said(&mut n), [], "stopped");
}

/// A state from before the voice bus: `upp.xbus` of version 2, which ends before the bus' words, and no section of the
/// port, whose words are its page's latches. The port goes on from them, set up or started, and the software starts it
/// as it does, by the control's bits.
#[test]
fn a_state_from_before_the_voice_bus_goes_on_with_its_port() {
    /// The bytes of the bus' words.
    const WORDS: usize = 5;
    let decl = |n: &UppNode, name: &str| *n.sections().iter().find(|d| d.name == *name).expect("the section");
    for (control, words) in [(SET_UP, vec![]), (STARTED, vec![LinkItem::Word(0x1234)])] {
        let mut then = joined(false);
        dsp_wr(&mut then, P_DXR, 0x1234);
        dsp_wr(&mut then, P_SPC, control);
        let mut n = speaking();
        for (name, mut bytes) in sections_of(&mut then) {
            let i = names(&n).iter().position(|s| *s == name).expect("the same section");
            let mut version = decl(&n, &name).version;
            if name == "upp.xbus" {
                bytes.truncate(bytes.len() - WORDS);
                version = 2;
            }
            let mut l = Loader::new(&name, &bytes).of_version(version);
            n.visit_section(i, &mut l);
            assert_eq!((l.remaining(), l.into_error()), (0, None), "{name}");
        }
        n.loaded();
        assert_eq!(dsp_rd(&mut n, P_SPC), control);
        let _ = steps(&mut n, FRAME + 2);
        assert_eq!(said(&mut n), words);
        let set_up = dsp_rd(&mut n, P_SPC);
        dsp_wr(&mut n, P_SPC, set_up | 0x00C0);
        let _ = steps(&mut n, FRAME + 2);
        assert_eq!(said(&mut n), [LinkItem::Word(0x1234)]);
    }
    let n = speaking();
    let port = names(&n)
        .into_iter()
        .find(|s| s.ends_with("lead3.pcm"))
        .expect("the port's section");
    let (xbus, port) = (decl(&n, "upp.xbus"), decl(&n, &port));
    assert_eq!((xbus.reads_from, xbus.version, xbus.optional), (2, 3, false));
    assert!(port.optional);
}

/// Without the voice bus the port is three latches, and the node has no section for it.
#[test]
fn a_board_without_the_voice_bus_has_latches_there() {
    let port_of = |n: &UppNode| names(n).iter().filter(|s| s.contains("lead3.pcm")).count();
    let mut n = node(&facts(BOARD), &lle_options(), false);
    assert_eq!((port_of(&n), port_of(&speaking())), (0, 1));
    dsp_wr(&mut n, P_SPC, STARTED);
    dsp_wr(&mut n, P_DRR, 0x5555);
    let _ = steps(&mut n, 2 * FRAME);
    assert_eq!(said(&mut n), []);
    assert_eq!((dsp_rd(&mut n, P_SPC), dsp_rd(&mut n, P_DRR)), (STARTED, 0x5555));
}
