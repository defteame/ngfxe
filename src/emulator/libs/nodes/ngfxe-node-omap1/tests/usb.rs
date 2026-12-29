// SPDX-License-Identifier: MPL-2.0

//! USB on the node (`ngfxe_node_omap1::usb`): the cable by its key, the supply of the chip's pins, what the controller
//! is told of the two, its two interrupts, and a PC's requests through the port, answered as the 9500's driver answers
//! them \[C:fw: 05.22's `EUsbcc.dll`\].

#![expect(clippy::unwrap_used, reason = "test code")]

mod support;

use ngfxe_cpu_arm::ArmBus as _;
use ngfxe_emu_core::surface::{Applied, Input, PhoneIo as _, PlugHow, PortKind};
use ngfxe_emu_core::{Node as _, NodeRun as _, Origin, RunExit, Time};
use ngfxe_emu_state::{Loader, Saver};
use ngfxe_ip_omap::omap1::latches::{CONFIG, FUNC_MUX_CTRL_0, MOD_CONF_CTRL_0, NATIVE};
use ngfxe_ip_omap::omap1::{gpio, intc, latches};
use ngfxe_ip_omap::w2fc::{self, device, interrupt, order, select, state, system};
use ngfxe_node_omap1::config::Start;
use ngfxe_node_omap1::fabric::Fab;
use ngfxe_node_omap1::wiring::l2;
use ngfxe_node_omap1::{Omap1Node, SDRAM_BASE, USB_PORT};
use ngfxe_usb::cable::{Outcome, Pipe, Report, Request, length};
use support::{bytes, later_parts, load_from_before, ms, node_of, usb_node_of};

const CODE: u32 = SDRAM_BASE + 0x8000;
/// The controller in the MPU's map.
const BLOCK: u32 = 0xFFFB_4000;
/// The line on the supply's enable input.
const ENABLE: u8 = 3;
/// `FUNC_MUX_CTRL_0`'s `VBUS_MODE` and `VBUS_CTRL`; `MOD_CONF_CTRL_0`'s choice of the pins' supply.
const TOLD: u32 = 1 << 18;
const THERE: u32 = 1 << 19;
const BY_SUPPLY: u32 = 1 << 17;
/// `ILRn`: the source is a level.
const LEVEL: u32 = 1 << 1;
/// The endpoint both ways in these tests, and `EPn` for a bulk one of 64 bytes.
const ENDPOINT: u8 = 3;
const BULK_64: u16 = 0xB000;

/// A start whose MPU stays in a loop.
fn idle() -> Start {
    Start {
        pieces: vec![(CODE, bytes(&[0xEAFF_FFFE]))], // B to itself
        entry: CODE,
        ..Start::default()
    }
}

/// The board's node, its MPU in a loop, the chip's configuration as both phones' software leaves it: the pins' supply
/// says whether a cable is there.
fn node() -> Omap1Node {
    let mut n = usb_node_of(idle(), ENABLE).unwrap();
    config(&mut n, latches::COMP_MODE_CTRL_0, NATIVE);
    config(&mut n, MOD_CONF_CTRL_0, BY_SUPPLY);
    for source in [l2::USB_GENERAL, l2::USB_PACKETS] {
        let sense = intc::L2_BASE + intc::ILR0 + u32::from(source) * 4;
        let _ = bus(&mut n).write32(sense, LEVEL, &Origin::default());
    }
    n
}

/// Runs `n` for `t`.
fn wait(n: &mut Omap1Node, t: Time) {
    let end = Time(n.now().0 + t.0);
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

fn config(n: &mut Omap1Node, off: u32, v: u32) {
    let _ = bus(n).write32(CONFIG.base + off, v, &Origin::default());
    wait(n, Time(1));
}

fn put(n: &mut Omap1Node, off: u32, v: u16) {
    let _ = bus(n).write16(BLOCK + off, v, &Origin::default());
    wait(n, Time(1));
}

fn get(n: &mut Omap1Node, off: u32) -> u16 {
    let v = bus(n).read16(BLOCK + off, &Origin::default()).value as u16;
    wait(n, Time(1));
    v
}

/// The supply's enable input high or low.
fn supply(n: &mut Omap1Node, on: bool) {
    for (off, v) in [
        (gpio::DATA_OUTPUT, u16::from(on) << ENABLE),
        (gpio::DIRECTION, !(1 << ENABLE)),
    ] {
        let _ = bus(n).write16(gpio::BASE + off, v, &Origin::default());
    }
    wait(n, Time(1));
}

/// Moves the cable as `how` says. Whether it moved.
fn cable(n: &mut Omap1Node, how: PlugHow) -> bool {
    matches!(n.input(&Input::Plug { id: 0, how }), Applied::Done { line: Some(_) })
}

/// Whether source `n` of the level 2 handler asks.
fn asks(n: &mut Omap1Node, source: u8) -> bool {
    let itr = bus(n).read32(intc::L2_BASE + intc::ITR, &Origin::default());
    itr.value >> source & 1 != 0
}

/// The PC sends `r`.
fn ask(n: &mut Omap1Node, r: &Request<'_>) {
    let (head, data) = r.write();
    for part in [&*head, data] {
        assert_eq!(n.port_send(0, part), part.len());
    }
}

/// What the port has said to the PC.
fn heard(n: &mut Omap1Node) -> Vec<(String, Vec<u8>)> {
    let mut b = vec![0; 1 << 16];
    let len = n.port_recv(0, &mut b);
    let mut b = &b[..len];
    let mut out = Vec::new();
    while !b.is_empty() {
        let (frame, rest) = b.split_at(length(b).unwrap());
        out.push(match Report::read(frame).unwrap() {
            Report::Port { connected } => (format!("port {connected}"), Vec::new()),
            Report::Reset => (String::from("reset"), Vec::new()),
            Report::Ended {
                endpoint,
                outcome,
                sent,
                data,
                ..
            } => {
                assert_eq!(outcome, Outcome::Done);
                (format!("endpoint {endpoint:02X} sent {sent}"), data.to_vec())
            }
        });
        b = rest;
    }
    out
}

fn said(what: &str) -> [(String, Vec<u8>); 1] {
    [(String::from(what), Vec::new())]
}

/// A phone the PC has reset, addressed and configured, its software at rest.
fn configured() -> Omap1Node {
    let mut n = node();
    supply(&mut n, true);
    assert!(cable(&mut n, PlugHow::In));
    let e = u32::from(ENDPOINT) * 4;
    for (off, v) in [
        (w2fc::EP0, 0x3001),
        (w2fc::EP0 + e, BULK_64 | 0x09),
        (w2fc::EP_TX + e, BULK_64 | 0x29),
        (w2fc::SYSCON1, system::LOCK | system::PULL_UP),
    ] {
        put(&mut n, off, v);
    }
    ask(&mut n, &Request::Attach);
    wait(&mut n, ms(110));
    assert_eq!(heard(&mut n), said("port true"));
    ask(&mut n, &Request::Reset);
    wait(&mut n, ms(80));
    assert_eq!(heard(&mut n), said("reset"));
    let control = |setup| Request::Control {
        address: u8::from(setup != [0, 5, 1, 0, 0, 0, 0, 0]),
        packet: 64,
        setup,
        data: &[],
    };
    ask(&mut n, &control([0, 5, 1, 0, 0, 0, 0, 0]));
    wait(&mut n, ms(5));
    assert_eq!(heard(&mut n), said("endpoint 00 sent 0"));
    ask(&mut n, &control([0, 9, 1, 0, 0, 0, 0, 0]));
    wait(&mut n, ms(1));
    // the software takes the request, says so and sends the empty status
    put(&mut n, w2fc::EP_NUM, select::SETUP);
    let packet: Vec<u16> = (0..4).map(|_| get(&mut n, w2fc::DATA)).collect();
    assert_eq!(packet, [0x0900, 1, 0, 0]);
    put(&mut n, w2fc::SYSCON2, device::CONFIGURED);
    put(&mut n, w2fc::EP_NUM, select::TO_HOST);
    put(&mut n, w2fc::CTRL, order::ENABLE);
    wait(&mut n, ms(1));
    assert_eq!(heard(&mut n), said("endpoint 00 sent 0"));
    while get(&mut n, w2fc::IRQ_SRC) != 0 {
        put(&mut n, w2fc::IRQ_SRC, interrupt::STATE | interrupt::EP0_TX);
    }
    n
}

/// The pins' supply is the cable's voltage behind the regulator, and says so to the controller; or the software says it.
#[test]
fn a_cable_shows_once_its_supply_is_on() {
    let mut n = node();
    assert_eq!(n.panel().usb, Some(false));
    put(&mut n, w2fc::IRQ_EN, interrupt::STATE);
    assert!(cable(&mut n, PlugHow::In) && !cable(&mut n, PlugHow::In));
    assert_eq!(n.panel().usb, Some(true));
    assert_eq!(get(&mut n, w2fc::DEVSTAT), 0, "the regulator is off");
    supply(&mut n, true);
    assert!(asks(&mut n, l2::USB_GENERAL));
    assert_eq!(get(&mut n, w2fc::DEVSTAT), state::ATTACHED);
    put(&mut n, w2fc::IRQ_SRC, interrupt::STATE);
    assert!(!asks(&mut n, l2::USB_GENERAL), "a level");
    assert!(cable(&mut n, PlugHow::Toggle));
    assert!(asks(&mut n, l2::USB_GENERAL));
    put(&mut n, w2fc::IRQ_SRC, interrupt::STATE);
    assert_eq!(get(&mut n, w2fc::DEVSTAT), 0);

    config(&mut n, FUNC_MUX_CTRL_0, TOLD | THERE);
    assert_eq!(get(&mut n, w2fc::DEVSTAT), state::ATTACHED, "the software's word");
    config(&mut n, FUNC_MUX_CTRL_0, TOLD);
    put(&mut n, w2fc::IRQ_SRC, interrupt::STATE);
    assert_eq!(get(&mut n, w2fc::DEVSTAT), 0);
}

/// The PC sees the phone while its software has the pull-up on and the pins have their supply, and sees it go with the
/// cable.
#[test]
fn the_pull_up_needs_the_supply() {
    let mut n = node();
    let mut ports = Vec::new();
    n.host_ports(&mut ports);
    let ports: Vec<_> = ports.iter().map(|p| (p.name, p.kind)).collect();
    assert_eq!(ports, [(USB_PORT, PortKind::Usb)]);
    ask(&mut n, &Request::Attach);
    assert!(cable(&mut n, PlugHow::In));
    put(&mut n, w2fc::SYSCON1, system::PULL_UP);
    wait(&mut n, ms(150));
    assert_eq!(heard(&mut n), said("port false"));
    supply(&mut n, true);
    wait(&mut n, ms(99));
    assert!(heard(&mut n).is_empty(), "the time a plug takes to sit");
    wait(&mut n, ms(2));
    assert_eq!(heard(&mut n), said("port true"));
    assert!(cable(&mut n, PlugHow::Out));
    wait(&mut n, ms(1));
    assert_eq!(heard(&mut n), said("port false"));
}

/// A packet each way through the FIFO; the endpoints' interrupt has a line of its own.
#[test]
fn packets_pass_both_ways() {
    let mut n = configured();
    let pipe = |endpoint| Pipe {
        address: 1,
        endpoint,
        packet: 64,
        interval: 0,
    };
    put(&mut n, w2fc::IRQ_EN, interrupt::EPN_RX | interrupt::EPN_TX);
    put(&mut n, w2fc::EP_NUM, u16::from(ENDPOINT));
    put(&mut n, w2fc::CTRL, order::ENABLE);
    let data: Vec<u8> = (0..10).collect();
    ask(
        &mut n,
        &Request::Out {
            pipe: pipe(ENDPOINT),
            data: &data,
        },
    );
    wait(&mut n, ms(1));
    assert_eq!(heard(&mut n), said("endpoint 03 sent 10"));
    assert!(asks(&mut n, l2::USB_PACKETS) && !asks(&mut n, l2::USB_GENERAL));
    assert_eq!(get(&mut n, w2fc::EPN_STAT) >> 8, u16::from(ENDPOINT));
    put(&mut n, w2fc::IRQ_SRC, interrupt::EPN_RX);
    assert!(!asks(&mut n, l2::USB_PACKETS));
    put(&mut n, w2fc::EP_NUM, u16::from(ENDPOINT) | select::FIFO);
    assert_eq!(get(&mut n, w2fc::RXFSTAT), 10);
    let got: Vec<u8> = (0..5).flat_map(|_| get(&mut n, w2fc::DATA).to_le_bytes()).collect();
    assert_eq!(got, data);

    put(
        &mut n,
        w2fc::EP_NUM,
        u16::from(ENDPOINT) | select::FIFO | select::TO_HOST,
    );
    for v in [0x0201, 0x0403] {
        put(&mut n, w2fc::DATA, v);
    }
    put(&mut n, w2fc::CTRL, order::ENABLE);
    ask(
        &mut n,
        &Request::In {
            pipe: pipe(ENDPOINT | 0x80),
            most: 512,
        },
    );
    wait(&mut n, ms(1));
    assert_eq!(heard(&mut n), [(String::from("endpoint 83 sent 0"), vec![1, 2, 3, 4])]);
    assert!(asks(&mut n, l2::USB_PACKETS));
    let (chip, port) = n.usb().unwrap();
    assert!(chip.n_in >= 1 && chip.n_out >= 1 && port.n_transactions >= 5);
    assert_eq!((chip.n_unmodelled, port.n_refused), (0, 0));
}

/// The peripherals' reset by the clock manager takes the controller's registers, so the PC sees the phone go.
#[test]
fn the_peripherals_reset_lets_the_pull_up_go() {
    use ngfxe_ip_omap::omap1::clocks::{self, RSTCT2};
    let mut n = configured();
    let _ = bus(&mut n).write16(clocks::CLKM_BASE + RSTCT2, 0, &Origin::default());
    wait(&mut n, ms(1));
    assert_eq!(get(&mut n, w2fc::SYSCON1), 0);
    assert_eq!(heard(&mut n), said("port false"));
}

/// A snapshot from before the controller had a model loads with it at its reset, no cable in and nothing on the bus,
/// whatever it did until then.
#[test]
fn a_snapshot_from_before_the_controller_loads_with_it_at_its_reset() {
    let mut n = configured();
    let descriptor = Request::Control {
        address: 1,
        packet: 64,
        setup: [0x80, 6, 0, 1, 0, 0, 18, 0],
        data: &[],
    };
    ask(&mut n, &descriptor);
    let mut new = usb_node_of(idle(), ENABLE).unwrap();
    let want = later_parts(&mut new);
    assert_ne!(later_parts(&mut n), want);
    load_from_before(&mut n, &mut new);
    assert_eq!(later_parts(&mut n), want);
    assert_eq!(n.panel().usb, Some(false));
}

/// A node saved with a request on the bus goes on as the one it was saved from.
#[test]
fn a_request_under_way_is_saved() {
    let saved = |n: &mut Omap1Node| -> Vec<(String, Vec<u8>)> {
        let names: Vec<String> = n.sections().iter().map(|s| s.name.to_string()).collect();
        let one = |(i, name)| {
            let mut w = Saver::new("a node's section");
            n.visit_section(i, &mut w);
            (name, w.finish().unwrap())
        };
        names.into_iter().enumerate().map(one).collect()
    };
    let mut a = configured();
    let mut b = node();
    let descriptor = Request::Control {
        address: 1,
        packet: 64,
        setup: [0x80, 6, 0, 1, 0, 0, 18, 0],
        data: &[],
    };
    ask(&mut a, &descriptor);
    for (i, (name, data)) in saved(&mut a).into_iter().enumerate() {
        let mut r = Loader::new(&name, &data);
        b.visit_section(i, &mut r);
        assert_eq!((r.remaining(), r.into_error()), (0, None), "{name}");
    }
    b.loaded();
    let [one, other] = [&mut a, &mut b].map(|n| {
        wait(n, ms(1));
        put(n, w2fc::EP_NUM, select::SETUP);
        assert_eq!(get(n, w2fc::DATA), 0x0680);
        put(n, w2fc::EP_NUM, select::FIFO | select::TO_HOST);
        put(n, w2fc::DATA, 0x0112);
        put(n, w2fc::CTRL, order::ENABLE);
        wait(n, ms(1));
        heard(n)
    });
    assert_eq!(one, other);
    for ((name, a), (_, b)) in saved(&mut a).into_iter().zip(saved(&mut b)) {
        assert!(a == b, "{name} differs");
    }
}

#[test]
fn only_a_board_with_the_supply_has_the_port() {
    let refused = usb_node_of(Start::default(), 16).err().unwrap();
    assert!(refused.to_string().contains("no line GPIO16"), "{refused}");
    let mut n = node_of(Start::default());
    assert!(n.panel().usb.is_none() && n.usb().is_none());
    let mut ports = Vec::new();
    n.host_ports(&mut ports);
    assert!(ports.is_empty());
    let how = PlugHow::In;
    assert_eq!(n.input(&Input::Plug { id: 0, how }), Applied::Unsupported);
}
