// SPDX-License-Identifier: MPL-2.0

//! A link's far end with a real loopback TCP endpoint beside the virtual PC: whoever has the cable keeps it until
//! done, and a tool that waited (its connection in the listen queue, its bytes in the socket) is taken with what it
//! sent meanwhile, in order.

use std::io::{Read, Write};
use std::net::TcpStream;
use std::time::{Duration, Instant};

use ngfxe_hostlink::virtual_pc::{Job, Transport, Update};
use ngfxe_hostlink::{Endpoint, FarEnd, Polled, TcpEndpoint};

/// Polls until `cond` holds for a poll's result, or a wall second has passed.
fn poll_until(f: &mut FarEnd<TcpEndpoint>, mut cond: impl FnMut(Polled, &FarEnd<TcpEndpoint>) -> bool) -> bool {
    let t0 = Instant::now();
    while t0.elapsed() < Duration::from_secs(1) {
        let p = f.poll();
        if cond(p, f) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    false
}

fn read_all(f: &mut FarEnd<TcpEndpoint>) -> Vec<u8> {
    let mut out = Vec::new();
    let t0 = Instant::now();
    while t0.elapsed() < Duration::from_millis(300) {
        let mut b = [0u8; 256];
        let n = f.read(&mut b);
        out.extend_from_slice(&b[..n]);
        std::thread::sleep(Duration::from_millis(1));
    }
    out
}

fn job() -> Job {
    Job::Exchange {
        typ: 0x1B,
        payload: vec![0x00, 0x01, 0x00, 0x07, 0x01, 0x00],
    }
}

#[test]
fn a_tool_connecting_while_the_virtual_pc_has_the_cable_waits_its_turn() {
    let ep = TcpEndpoint::open("127.0.0.1:0").expect("listening");
    let addr = ep.addr().to_owned();
    let mut f = FarEnd::new(Some(ep), Transport::Fbus, Duration::ZERO);
    f.pc_mut().push(job()).expect("an FBUS job");
    assert_eq!(
        f.poll(),
        Polled { gone: false, new: true },
        "the virtual PC takes the free cable"
    );
    assert!(f.pc_holds());
    let first = read_all(&mut f);
    assert_eq!(&first[..4], &[0x1E, 0x00, 0x0C, 0x1B], "the virtual PC's request");
    // a tool connects and talks: the OS accepts its connection into the listen queue; the far end does not take it
    let mut tool = TcpStream::connect(&addr).expect("the tool connects");
    tool.write_all(b"UUwaiting").expect("its bytes go into the socket");
    assert!(
        !poll_until(&mut f, |p, _| p.new || p.gone),
        "the tool is not taken while the virtual PC has the cable"
    );
    assert_eq!(f.peer(), "virtual PC");
    // the virtual PC's jobs end: it releases the cable, and the tool is taken at the same poll with what it sent
    // meanwhile
    f.pc_mut().stop_all("the test is done with it");
    assert_eq!(
        read_all(&mut f),
        ngfxe_pc::fbus::link::closing_frame(),
        "its last frame leaves the phone ready for the tool"
    );
    assert!(poll_until(&mut f, |p, _| p.gone && p.new), "handed over in one poll");
    assert!(f.connected() && !f.pc_holds());
    assert!(f.peer().starts_with("127.0.0.1:"), "{}", f.peer());
    assert_eq!(read_all(&mut f), b"UUwaiting");
    // the phone's bytes now go to the tool
    assert_eq!(f.write(b"phone"), 5);
    let _ = f.poll();
    tool.set_read_timeout(Some(Duration::from_secs(1))).expect("a timeout");
    let mut got = [0u8; 5];
    tool.read_exact(&mut got).expect("the phone's bytes reach the tool");
    assert_eq!(&got, b"phone");
    let c = f.counts();
    assert_eq!(
        (c.clients, c.refused),
        (2, 0),
        "the virtual PC and the tool, nobody refused"
    );
}

#[test]
fn a_tool_that_has_the_cable_keeps_it_until_it_leaves() {
    let ep = TcpEndpoint::open("127.0.0.1:0").expect("listening");
    let addr = ep.addr().to_owned();
    let mut f = FarEnd::new(Some(ep), Transport::Fbus, Duration::ZERO);
    let tool = TcpStream::connect(&addr).expect("the tool connects");
    assert!(poll_until(&mut f, |p, _| p.new), "the tool takes the free cable");
    assert!(f.paced(), "a tool's client: guest time follows the wall");
    let id = f.pc_mut().push(job()).expect("an FBUS job");
    assert!(!poll_until(&mut f, |p, _| p.new || p.gone), "the job waits");
    let mut ups = Vec::new();
    f.pc_mut().drain(&mut ups);
    let waits: Vec<&Update> = ups.iter().filter(|u| matches!(u, Update::Note { .. })).collect();
    assert!(
        matches!(waits.as_slice(), [Update::Note { id: i, text }] if *i == id && text.starts_with("waiting: a PC tool (127.0.0.1:")),
        "noted once: {ups:?}"
    );
    drop(tool);
    assert!(
        poll_until(&mut f, |p, f| p.gone && f.pc_holds()),
        "the tool leaves, the virtual PC takes the cable"
    );
    assert!(!f.paced());
    let req = read_all(&mut f);
    assert_eq!(&req[..4], &[0x1E, 0x00, 0x0C, 0x1B]);
}
