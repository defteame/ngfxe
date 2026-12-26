// SPDX-License-Identifier: MPL-2.0

//! The DSP's own serial port on the node (`ngfxe_node_wd2`'s `voice`), started and stopped through its ports as the
//! 7610's DSP program does: its frames come by themselves and request nothing of the DSP.

mod support;

use support::two::*;

use ngfxe_cpu_c55x::{C55xBus, int_line};
use ngfxe_emu_core::{Origin, StepNode};
use ngfxe_ip_lead3::pcm::{PORT, PcmPort, RATE_HZ};
use ngfxe_node_wd2::dsp::lines;
use ngfxe_node_wd2::{TIME_BASE, Wd2Node};

const AT: Origin = Origin {
    pc: 0x82_E1EE,
    lr: 0,
    mode: 0,
};
const DRR: u16 = PORT as u16;
const DXR: u16 = PORT as u16 + 1;
const SPC: u16 = PORT as u16 + 2;
/// A frame in the node's steps.
const FRAME: u64 = TIME_BASE.step_hz() / RATE_HZ as u64;

fn pcm(n: &Wd2Node) -> &PcmPort {
    &n.fab().d.lle.as_deref().unwrap().pcm
}

/// Whether vector 4 is requested of the DSP, where the program serves the port.
fn requested(n: &Wd2Node) -> bool {
    let v4 = int_line(4).unwrap();
    lines(n.fab()).0 & v4.0 != 0
}

fn write(n: &mut Wd2Node, port: u16, v: u16) {
    n.fab_mut().running = true;
    C55xBus::io_write(n.fab_mut(), port, v, AT).unwrap();
    n.fab_mut().running = false;
}

fn read(n: &mut Wd2Node, port: u16) -> u16 {
    n.fab_mut().running = true;
    let v = C55xBus::io_read(n.fab_mut(), port, AT).unwrap();
    n.fab_mut().running = false;
    v
}

/// The port keeps its three registers for the DSP and is still until its start. Then a frame ends every 125 µs until the
/// stop, the DSP not asked for: the codec interface's frames are what its program serves the port at, and a second
/// request beside them had it take two samples for each that went out. With no voice link the microphone is silent.
#[test]
fn the_port_s_frames_ask_nothing_of_the_dsp() {
    let mut n = build(&[0xEAFF_FFFE], &idles());
    run(&mut n, 1_000);
    write(&mut n, SPC, 0x0029);
    assert_eq!(read(&mut n, SPC), 0x0029);
    run(&mut n, 10_000);
    assert_eq!((pcm(&n).frames, requested(&n)), (0, false), "set up, not started");
    write(&mut n, SPC, 0x00E9);
    write(&mut n, SPC, 0x00E8);
    write(&mut n, DXR, 0);
    let from = pcm(&n).due() - FRAME;
    assert_eq!(from, n.clock().steps, "from its start on");
    run(&mut n, from + FRAME - 1);
    assert_eq!((pcm(&n).frames, requested(&n)), (0, false));
    for k in 1..=40u64 {
        run(&mut n, from + k * FRAME);
        assert_eq!((pcm(&n).frames, requested(&n)), (k, false), "frame {k}");
        assert_eq!(read(&mut n, DRR), 0);
        write(&mut n, DXR, 0x1234);
    }
    write(&mut n, SPC, 0x0028);
    write(&mut n, SPC, 0x0029);
    run(&mut n, from + 60 * FRAME);
    assert_eq!((pcm(&n).frames, requested(&n)), (40, false), "stopped");
}
