// SPDX-License-Identifier: MPL-2.0

//! The cable's frames: each reads back as it was written, and nothing else reads as one.

use ngfxe_usb::cable::{DATA_MAX, FRAME_MAX, Head, Outcome, Pipe, Report, Request, length};
use proptest::prelude::*;

fn whole((head, data): (Head, &[u8])) -> Vec<u8> {
    let mut b = head.to_vec();
    b.extend_from_slice(data);
    b
}

const PIPE: Pipe = Pipe {
    address: 1,
    endpoint: 0x82,
    packet: 64,
    interval: 0,
};

#[test]
fn every_request_reads_back() {
    let setup = [0x80, 6, 0, 1, 0, 0, 18, 0];
    let long = vec![0xA5; DATA_MAX];
    for r in [
        Request::Attach,
        Request::Reset,
        Request::Control {
            address: 0,
            packet: 8,
            setup,
            data: &[],
        },
        Request::Control {
            address: 3,
            packet: 64,
            setup,
            data: &long,
        },
        Request::Out { pipe: PIPE, data: &[] },
        Request::Out {
            pipe: PIPE,
            data: &long,
        },
        Request::In { pipe: PIPE, most: 512 },
        Request::Cancel {
            address: 1,
            endpoint: 0x82,
            afresh: false,
        },
        Request::Cancel {
            address: 1,
            endpoint: 2,
            afresh: true,
        },
    ] {
        let b = whole(r.write());
        assert!(b.len() <= FRAME_MAX);
        assert_eq!(length(&b), Some(b.len()));
        assert_eq!(Request::read(&b), Some(r));
        assert_eq!(Report::read(&b), None, "a request is no report");
    }
}

#[test]
fn every_report_reads_back() {
    let long = vec![0x5A; DATA_MAX];
    let mut all = vec![
        Report::Port { connected: true },
        Report::Port { connected: false },
        Report::Reset,
    ];
    for outcome in [
        Outcome::Done,
        Outcome::Stalled,
        Outcome::Silent,
        Outcome::Gone,
        Outcome::TooMuch,
    ] {
        all.push(Report::Ended {
            address: 1,
            endpoint: 0x82,
            outcome,
            sent: 300,
            data: &long,
        });
    }
    for r in all {
        let b = whole(r.write());
        assert!(b.len() <= FRAME_MAX);
        assert_eq!(Report::read(&b), Some(r));
        assert_eq!(Request::read(&b), None, "a report is no request");
    }
}

/// The bytes on the cable are part of every recorded run, so they stay as they are.
#[test]
fn the_bytes_are_these() {
    let r = Request::Out {
        pipe: PIPE,
        data: &[1, 2],
    };
    assert_eq!(whole(r.write()), [4, 6, 0, 1, 0x82, 64, 0, 1, 2]);
    let r = Report::Ended {
        address: 1,
        endpoint: 2,
        outcome: Outcome::Stalled,
        sent: 0x102,
        data: &[9],
    };
    assert_eq!(whole(r.write()), [0x83, 6, 0, 1, 2, 1, 2, 1, 9]);
}

proptest! {
    /// Any bytes at all: a frame or none, never a panic; what reads as one writes the same bytes again.
    #[test]
    fn any_bytes_are_read(b in proptest::collection::vec(any::<u8>(), 0..64)) {
        let mut framed = b.clone();
        let body = (b.len().saturating_sub(1) as u16).to_le_bytes();
        framed.splice(b.len().min(1)..b.len().min(1), body);
        for bytes in [&b, &framed] {
            if let Some(r) = Request::read(bytes) {
                let again = whole(r.write());
                prop_assert_eq!(Request::read(&again), Some(r));
            }
            if let Some(r) = Report::read(bytes) {
                let again = whole(r.write());
                prop_assert_eq!(Report::read(&again), Some(r));
            }
        }
    }
}
