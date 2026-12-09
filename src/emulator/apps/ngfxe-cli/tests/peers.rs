// SPDX-License-Identifier: MPL-2.0

//! `ngfxe fbus` and `ngfxe irda` without an emulator: the usage refusals and their exit codes, the refusal to keep what
//! a phone sends inside a git work tree, and one FBUS exchange with a scripted phone on a TCP port (the request on the
//! wire, the ACK of the answer, the result as `--json` and as lines). The host-link tests (`tests/tests/hostlink_*.rs`)
//! run them against the phone itself.

use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::PathBuf;
use std::time::Duration;

use ngfxe_cli::exit;

mod support;
use support::ngfxe;

#[test]
fn usage_refusals() {
    for args in [
        &["fbus", "identify", "--tcp", "host:port"][..],
        &["fbus", "send", "--tcp", "127.0.0.1:9", "1B", "zz"][..],
        &["fbus", "send", "--tcp", "127.0.0.1:9", "1B", "0"][..],
        &["fbus", "send", "--tcp", "127.0.0.1:9", "1B", "+a"][..],
        &["fbus", "send", "--tcp", "127.0.0.1:9", "+1B", "00"][..],
        &["fbus", "identify"][..],
        &["fbus", "identify", "--tcp", "127.0.0.1:9", "--as", "phoenix"][..],
        &["irda", "receive", "--tcp", "x"][..],
        &["irda", "send", "--tcp", "127.0.0.1:9"][..],
    ] {
        let (code, _, err) = ngfxe(args);
        assert_eq!(code, exit::USAGE, "{args:?}: {err}");
    }
}

#[test]
fn what_a_phone_sends_is_never_kept_in_a_git_work_tree() {
    let here = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let out = here.join("target-received");
    let (code, _, err) = ngfxe(&[
        "irda",
        "receive",
        "--tcp",
        "127.0.0.1:9",
        "--out",
        &out.display().to_string(),
    ]);
    assert_eq!(code, exit::REJECTED, "{err}");
    assert!(err.contains("inside a git work tree"), "{err}");
    assert!(!out.exists(), "nothing was made");
}

/// FBUS v2's checksums over a frame.
fn sums(f: &[u8]) -> [u8; 2] {
    let mut c = [0u8; 2];
    for (i, b) in f.iter().enumerate() {
        c[i & 1] ^= b;
    }
    c
}

/// A frame from the phone to the PC.
fn to_pc(typ: u8, block: &[u8]) -> Vec<u8> {
    let mut f = vec![0x1E, 0x0C, 0x00, typ, 0, block.len() as u8];
    f.extend_from_slice(block);
    if block.len() % 2 == 1 {
        f.push(0);
    }
    let c = sums(&f);
    f.extend_from_slice(&c);
    f
}

/// A phone on a TCP port that answers one request: its ACK, then `answer` as a message of the request's type. It
/// gives back every byte the PC sent.
fn one_answer(answer: Vec<u8>) -> (String, std::thread::JoinHandle<Vec<u8>>) {
    let l = TcpListener::bind("127.0.0.1:0").expect("a port");
    let addr = l.local_addr().expect("its address").to_string();
    let h = std::thread::spawn(move || {
        let (mut s, _) = l.accept().expect("the PC connects");
        s.set_read_timeout(Some(Duration::from_millis(300))).expect("a timeout");
        let mut got = Vec::new();
        let mut buf = [0u8; 512];
        let mut answered = false;
        for _ in 0..20 {
            match s.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => got.extend_from_slice(&buf[..n]),
                Err(_) => {}
            }
            // the request is whole: header + block + pad + checksums
            let at = got.iter().position(|b| *b == 0x1E).unwrap_or(got.len());
            let got = &got[at..];
            if !answered && got.len() >= 6 {
                let n = usize::from(got[5]);
                if got.len() >= 6 + n + (n & 1) + 2 {
                    let (typ, seq) = (got[3], got[6 + n - 1]);
                    let mut block = answer.clone();
                    block.extend_from_slice(&[0x01, 0x40]);
                    let mut out = to_pc(0x7F, &[typ, seq & 0x0F]);
                    out.extend(to_pc(typ, &block));
                    s.write_all(&out).expect("the answer goes out");
                    answered = true;
                }
            }
        }
        got
    });
    (addr, h)
}

#[test]
fn one_exchange_with_a_scripted_phone() {
    let answer = vec![0x01, 0x39, 0x00, 0x08, 0xAB];
    let (addr, phone) = one_answer(answer.clone());
    let (code, out, err) = ngfxe(&["fbus", "send", "--tcp", &addr, "1B", "0001000701", "00", "--json"]);
    assert_eq!(code, exit::OK, "{err}");
    assert_eq!(
        out, "{\n \"type\": \"1B\",\n \"payload\": \"01 39 00 08 ab\",\n \"frames\": 1\n}\n",
        "json.dumps(…, indent=1)'s shape"
    );
    let wire = phone.join().expect("the phone");
    // gnokii's first frame of a session (0x60), then the ACK of the phone's answer (its sequence 0x40 -> 0)
    let mut want = vec![
        0x1E, 0x00, 0x0C, 0x1B, 0x00, 0x08, 0x00, 0x01, 0x00, 0x07, 0x01, 0x00, 0x01, 0x60,
    ];
    let c = sums(&want);
    want.extend_from_slice(&c);
    let mut ack = vec![0x1E, 0x00, 0x0C, 0x7F, 0x00, 0x02, 0x1B, 0x00];
    let c = sums(&ack);
    ack.extend_from_slice(&c);
    want.extend(ack);
    // and the closing frame (0x67): the phone expects the next tool at sequence number 0
    let mut close = vec![
        0x1E, 0x00, 0x0C, 0x10, 0x00, 0x07, 0x00, 0x01, 0x00, 0x10, 0x00, 0x01, 0x67, 0x00,
    ];
    let c = sums(&close);
    close.extend_from_slice(&c);
    want.extend(&close);
    assert_eq!(wire, want);
    // the same as lines
    let (addr, phone) = one_answer(answer);
    let (code, out, _) = ngfxe(&["fbus", "send", "--tcp", &addr, "1B", "00 01 00 07 01 00"]);
    assert_eq!(code, exit::OK);
    assert_eq!(
        out,
        "type             \"1B\"\npayload          \"01 39 00 08 ab\"\nframes           1\n"
    );
    let _ = phone.join();
    // `reset` ends with that frame too, after the line that takes the cable back from a serial port
    let (addr, phone) = one_answer(Vec::new());
    let (code, out, err) = ngfxe(&["fbus", "reset", "--tcp", &addr]);
    assert_eq!(
        (code, out.trim_end()),
        (exit::OK, "the phone is ready for another tool"),
        "{err}"
    );
    let wire = phone.join().expect("the phone");
    assert!(wire.windows(12).any(|w| w == b"AT*NOKIAFBUS"), "{wire:02X?}");
    assert!(wire.ends_with(&close), "{wire:02X?}");
}
