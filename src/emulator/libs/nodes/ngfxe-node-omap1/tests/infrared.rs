// SPDX-License-Identifier: MPL-2.0

//! The infrared transceiver on the node, reached as the 9500's driver reaches it \[C:fw: 05.22's `Euart3.pdd`\]: UART3
//! in its SIR mode, frames started by hand, the light a host port.

#![expect(clippy::unwrap_used, reason = "test code")]

mod support;

use ngfxe_cpu_arm::ArmBus as _;
use ngfxe_digest::crc::crc16_x25;
use ngfxe_emu_core::surface::PhoneIo as _;
use ngfxe_emu_core::{Node as _, NodeRun as _, Origin, RunExit, Time};
use ngfxe_emu_state::{Loader, Saver};
use ngfxe_ip_omap::omap1::clocks::{self, enable};
use ngfxe_ip_omap::omap1::uart::sir::{self, control, event};
use ngfxe_ip_omap::omap1::uart::{BASES, DIV_EN, IER, IIR, LCR, LSR, MDR1, OSC_12M_SEL, RHR, SCR};
use ngfxe_node_omap1::config::Start;
use ngfxe_node_omap1::fabric::Fab;
use ngfxe_node_omap1::{IR_PORT, Omap1Node, SDRAM_BASE};
use support::{bytes, infrared_node_of, later_parts, load_from_before, ms, node_of};

const CODE: u32 = SDRAM_BASE + 0x8000;
/// A character at the driver's first rate, 9,600 bit/s, in microseconds, rounded up.
const CHAR_US: u64 = 1041;
/// What the driver has before a frame: ten characters and the BOF.
const XBOFS: usize = 10;
const DATA: [u8; 6] = [0xFF, 0x3F, 0xC0, 0x7D, 0x01, 0xC1];

/// A start whose MPU stays in a loop.
fn idle() -> Start {
    Start {
        pieces: vec![(CODE, bytes(&[0xEAFF_FFFE]))], // B to itself
        entry: CODE,
        ..Start::default()
    }
}

/// The board's node, its MPU in a loop, UART3 as the driver sets it up, the transceiver on.
fn node() -> Omap1Node {
    let mut n = infrared_node_of(idle(), 3).unwrap();
    let xorpck = clocks::CLKM_BASE + clocks::IDLECT2;
    let _ = bus(&mut n).write16(xorpck, enable::XORPCK, &Origin::default());
    wait(&mut n, 1);
    for (off, v) in [
        (MDR1, 7),
        (IIR, 0x57),
        (sir::SFREGL, 0x04),
        (sir::SFREGH, 0x08),
        (sir::MDR2, 0),
        (sir::BLR, 0),
        (sir::EBLR, XBOFS as u8 + 1),
        (OSC_12M_SEL, 1),
        (LCR, DIV_EN | 3),
        (RHR, 12),
        (IER, 0),
        (LCR, 3),
        (MDR1, sir::SCT | sir::MODE),
        (SCR, 1),
        (sir::ACREG, control::SD_MOD),
        (IER, event::UNDERRUN | event::OVERRUN | event::LAST),
    ] {
        put(&mut n, off, v);
    }
    n
}

/// Runs `n` for `us` microseconds.
fn wait(n: &mut Omap1Node, us: u64) {
    let end = Time(n.now().0 + ms(1).0 * us / 1000);
    while n.now() < end {
        let exit = n.run_to(end);
        assert!(matches!(exit, RunExit::Limit | RunExit::Yield), "{exit:?}");
    }
}

/// The bus as an instruction of the MPU that ends now has it.
fn bus(n: &mut Omap1Node) -> &mut Fab {
    let now = n.now();
    n.fab_mut().instruction_ends(|| now);
    n.fab_mut()
}

fn put(n: &mut Omap1Node, off: u32, v: u8) {
    let _ = bus(n).write8(BASES[2] + off, v, &Origin::default());
    wait(n, 1);
}

fn get(n: &mut Omap1Node, off: u32) -> u8 {
    bus(n).read8(BASES[2] + off, &Origin::default()).value as u8
}

/// `data` as it is on the light, `fill` characters before it.
fn frame(fill: usize, data: &[u8]) -> Vec<u8> {
    let mut out = vec![0xFF; fill];
    out.push(0xC0);
    for &b in data.iter().chain(&crc16_x25(data).to_le_bytes()) {
        if matches!(b, 0xC0 | 0xC1 | 0x7D) {
            out.extend([0x7D, b ^ 0x20]);
        } else {
            out.push(b);
        }
    }
    out.push(0xC1);
    out
}

/// `data` sent by the driver's steps.
fn tell(n: &mut Omap1Node, data: &[u8]) {
    put(n, sir::SFLSR, data.len() as u8);
    put(n, sir::RESUME, 0);
    for &b in data {
        put(n, RHR, b);
    }
    put(n, sir::ACREG, control::SD_MOD | control::SCTX_EN);
}

/// What the host sees on the light.
fn seen(n: &mut Omap1Node) -> Vec<u8> {
    let mut out = vec![0; 256];
    let got = n.port_recv(0, &mut out);
    out.truncate(got);
    out
}

/// The next received frame, its checksum with it, its faults in front.
fn read(n: &mut Omap1Node) -> (u8, Vec<u8>) {
    let len = u16::from_le_bytes([get(n, sir::SFREGL), get(n, sir::SFREGH)]);
    let faults = get(n, sir::SFLSR);
    let data = (0..len).map(|_| get(n, RHR)).collect();
    wait(n, 1);
    (faults, data)
}

#[test]
fn a_frame_goes_out_on_the_light_and_another_comes_in() {
    let mut n = node();
    let mut ports = Vec::new();
    n.host_ports(&mut ports);
    assert_eq!(ports.iter().map(|p| p.name).collect::<Vec<_>>(), [IR_PORT]);
    assert!(n.port_live(0));

    let light = frame(XBOFS, &DATA);
    tell(&mut n, &DATA);
    wait(&mut n, (light.len() as u64 - 2) * CHAR_US);
    assert_eq!(get(&mut n, IIR), 0, "the end is not out yet");
    wait(&mut n, 3 * CHAR_US);
    assert_eq!(seen(&mut n), light);
    let mut want = DATA.to_vec();
    want.extend(crc16_x25(&DATA).to_le_bytes());
    assert_eq!(get(&mut n, IIR), event::LAST, "it sees its own light");
    assert_eq!(read(&mut n), (0, want.clone()));

    let light = frame(3, &DATA);
    assert_eq!(n.port_send(0, &light), light.len());
    assert_eq!(n.port_pending(0) as usize, light.len());
    wait(&mut n, (light.len() as u64 - 1) * CHAR_US);
    assert_eq!((n.port_pending(0), get(&mut n, IIR)), (1, 0));
    wait(&mut n, 2 * CHAR_US);
    assert_eq!((n.port_pending(0), get(&mut n, IIR)), (0, event::LAST));
    assert_eq!(read(&mut n), (0, want));
    assert!(seen(&mut n).is_empty(), "it doesn't send back what it sees");
}

/// With the transceiver off nothing is sent or seen; as a plain UART the port is the boards' debug port.
#[test]
fn a_dark_transceiver_sends_and_sees_nothing() {
    let mut n = node();
    put(&mut n, sir::ACREG, 0);
    assert!(!n.port_live(0));
    n.port_send(0, &frame(0, &DATA));
    assert_eq!(n.port_pending(0), 0);
    wait(&mut n, 20 * CHAR_US);
    assert_eq!(get(&mut n, LSR) & sir::line::RX_FIFO_E, sir::line::RX_FIFO_E);

    put(&mut n, MDR1, 0);
    put(&mut n, sir::ACREG, control::SD_MOD);
    assert!(!n.port_live(0), "not in the infrared's mode");
    for b in *b"hi" {
        put(&mut n, RHR, b);
    }
    wait(&mut n, 3 * CHAR_US);
    assert!(seen(&mut n).is_empty());
    assert_eq!(n.fab().console.unfinished(), "hi");
}

/// A snapshot from before the infrared had a model loads with its mode and the light at their reset, whatever they did
/// until then.
#[test]
fn a_snapshot_from_before_the_infrared_loads_with_it_at_its_reset() {
    let mut n = node();
    tell(&mut n, &DATA);
    wait(&mut n, 3 * CHAR_US);
    let mut new = infrared_node_of(idle(), 3).unwrap();
    let want = later_parts(&mut new);
    assert_ne!(later_parts(&mut n), want);
    load_from_before(&mut n, &mut new);
    assert_eq!(later_parts(&mut n), want);
}

/// A node saved in the middle of a frame, its own or the host's that waits behind it, goes on as the one it was saved
/// from.
#[test]
fn a_frame_under_way_is_saved() {
    let saved = |n: &mut Omap1Node| -> Vec<(String, Vec<u8>)> {
        let names: Vec<String> = n.sections().iter().map(|s| s.name.to_string()).collect();
        let one = |(i, name)| {
            let mut w = Saver::new("a node's section");
            n.visit_section(i, &mut w);
            (name, w.finish().unwrap())
        };
        names.into_iter().enumerate().map(one).collect()
    };
    let light = frame(XBOFS, &DATA);
    let mut a = node();
    let mut b = node();
    tell(&mut a, &DATA);
    a.port_send(0, &light);
    for own in [&light[..], &[]] {
        wait(&mut a, (light.len() as u64 - 5) * CHAR_US + CHAR_US / 2);
        for (i, (name, data)) in saved(&mut a).into_iter().enumerate() {
            let mut r = Loader::new(&name, &data);
            b.visit_section(i, &mut r);
            assert_eq!((r.remaining(), r.into_error()), (0, None), "{name}");
        }
        b.loaded();
        for n in [&mut a, &mut b] {
            wait(n, 5 * CHAR_US);
            assert_eq!(seen(n), own);
            let (faults, data) = read(n);
            assert_eq!((faults, &data[..DATA.len()]), (0, &DATA[..]));
        }
    }
    for ((name, a), (_, b)) in saved(&mut a).into_iter().zip(saved(&mut b)) {
        assert!(a == b, "{name} differs");
    }
}

#[test]
fn only_uart3_has_the_mode_and_only_a_transceiver_the_port() {
    let refused = infrared_node_of(Start::default(), 1).err().unwrap();
    assert!(refused.to_string().contains("not on UART3"), "{refused}");
    let mut ports = Vec::new();
    node_of(Start::default()).host_ports(&mut ports);
    assert!(ports.is_empty());
}
