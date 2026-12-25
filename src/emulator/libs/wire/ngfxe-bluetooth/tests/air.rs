// SPDX-License-Identifier: MPL-2.0

//! The air's frames: each kind read back as it was written, and what a cut or foreign one is read as.

use ngfxe_bluetooth::air::{self, Body, DATA_MAX, EVERYONE, FRAME_MAX, Frame};
use proptest::prelude::*;

const A: [u8; 6] = [1, 2, 3, 4, 5, 6];
const B: [u8; 6] = [7, 8, 9, 10, 11, 12];

/// One of each kind.
fn bodies() -> Vec<Body<'static>> {
    vec![
        Body::Hello,
        Body::Inquiry([0x33, 0x8B, 0x9E]),
        Body::Found([0x04, 0x01, 0x52]),
        Body::NameAsk,
        Body::Name("Büro".as_bytes()),
        Body::Name(&[]),
        Body::Page {
            class: [1, 2, 3],
            version: [1, 10, 0, 7, 0],
            features: [0xFF, 0xFF, 5, 0, 0, 0, 0, 9],
        },
        Body::Accept {
            version: [2, 0, 0, 1, 0],
            features: [8, 7, 6, 5, 4, 3, 2, 1],
            master: true,
        },
        Body::Refuse(0x0D),
        Body::Detach(0x13),
        Body::Data {
            first: true,
            bytes: &[0x5A; DATA_MAX],
        },
        Body::Data {
            first: false,
            bytes: &[],
        },
        Body::Poll,
        Body::Alive,
        Body::Pair(b"1234"),
        Body::Paired([3; 16]),
        Body::Key([4; 16]),
        Body::KeyOk,
        Body::No(0x05),
        Body::Encrypt(true),
        Body::EncryptIs(false),
        Body::Role,
        Body::RoleIs(0),
    ]
}

#[test]
fn every_kind_reads_back() {
    for body in bodies() {
        let f = Frame { to: A, from: B, body };
        let w = f.write();
        assert!(w.len() <= FRAME_MAX);
        assert_eq!(air::length(&w), Some(w.len()));
        assert_eq!(air::read(&w), Some(f), "{body:?}");
    }
}

#[test]
fn the_bytes_of_a_frame() {
    let f = Frame {
        to: EVERYONE,
        from: A,
        body: Body::Inquiry([0x33, 0x8B, 0x9E]),
    };
    assert_eq!(
        &f.write()[..],
        [
            16, 0, 2, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 1, 2, 3, 4, 5, 6, 0x33, 0x8B, 0x9E
        ]
    );
}

#[test]
fn a_cut_or_foreign_frame_is_none() {
    for body in bodies() {
        let w = Frame { to: A, from: B, body }.write();
        for n in 0..w.len() {
            assert_eq!(air::read(&w[..n]), None, "its length says more");
        }
    }
    assert_eq!(air::length(&[5]), None);
    // a kind not known here, its length whole
    let mut w = Frame {
        to: A,
        from: B,
        body: Body::Hello,
    }
    .write()
    .to_vec();
    w[2] = 200;
    assert_eq!((air::length(&w), air::read(&w)), (Some(15), None));
}

#[test]
fn what_is_too_long_is_cut() {
    let f = |body| Frame { to: A, from: B, body }.write();
    assert_eq!(f(Body::Name(&[b'a'; 300])), f(Body::Name(&[b'a'; 248])));
    assert_eq!(f(Body::Pair(&[b'1'; 20])), f(Body::Pair(&[b'1'; 16])));
    let long = Body::Data {
        first: true,
        bytes: &[1; 400],
    };
    assert_eq!(f(long).len(), FRAME_MAX);
}

#[test]
fn a_packets_time_on_the_air() {
    assert_eq!(
        [0, 27, 28, 183, 184, 339].map(air::air_us),
        [1250, 1250, 2500, 2500, 3750, 3750]
    );
}

proptest! {
    /// Any bytes read without a panic, and what reads is written back as it came.
    #[test]
    fn any_bytes(kind in 0u8..32, rest in prop::collection::vec(any::<u8>(), 12..FRAME_MAX - 3)) {
        let mut w = ((1 + rest.len()) as u16).to_le_bytes().to_vec();
        w.push(kind);
        w.extend(&rest);
        if let Some(f) = air::read(&w) {
            let again = f.write();
            prop_assert_eq!(air::read(&again), Some(f));
        }
    }
}
