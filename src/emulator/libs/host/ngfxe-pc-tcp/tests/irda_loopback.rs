// SPDX-License-Identifier: MPL-2.0

//! The IrDA stack against itself: the peer's `send` (the primary: discovery, SNRM, IAS client, Tiny TP, OBEX PUT)
//! pushing to its own `receive` (the secondary: an XID answer, UA, the IAS server, OBEX server) over an in-memory
//! air, in real time on two threads (the discovery's slots take 3.6 s). What went in comes out under its name, with
//! its length and type, in the packets the OBEX limit allows.

use std::io;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use ngfxe_pc_tcp::irda::{self, Options, Sent};
use ngfxe_pc_tcp::wire::{Recv, Wire};

/// One end of an in-memory air.
struct End {
    tx: Sender<Vec<u8>>,
    rx: Receiver<Vec<u8>>,
    pending: Vec<u8>,
    t0: Instant,
}

fn air() -> (End, End) {
    let (ta, rb) = mpsc::channel();
    let (tb, ra) = mpsc::channel();
    let t0 = Instant::now();
    (
        End {
            tx: ta,
            rx: ra,
            pending: Vec::new(),
            t0,
        },
        End {
            tx: tb,
            rx: rb,
            pending: Vec::new(),
            t0,
        },
    )
}

impl Wire for End {
    fn send(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.tx
            .send(bytes.to_vec())
            .map_err(|_| io::Error::from(io::ErrorKind::BrokenPipe))
    }

    fn recv(&mut self, buf: &mut [u8], timeout: Duration) -> io::Result<Recv> {
        if self.pending.is_empty() {
            match self.rx.recv_timeout(timeout) {
                Ok(b) => self.pending = b,
                Err(RecvTimeoutError::Timeout) => return Ok(Recv::Quiet),
                Err(RecvTimeoutError::Disconnected) => return Ok(Recv::Closed),
            }
        }
        let n = self.pending.len().min(buf.len());
        buf[..n].copy_from_slice(&self.pending[..n]);
        self.pending.drain(..n);
        Ok(Recv::Data(n))
    }

    fn now(&self) -> Duration {
        self.t0.elapsed()
    }
}

/// A protocol log kept in memory.
fn log(lines: &Arc<Mutex<Vec<String>>>, who: &'static str) -> Option<irda::Log> {
    let l = Arc::clone(lines);
    Some(Box::new(move |s: &str| l.lock().unwrap().push(format!("{who} {s}"))))
}

#[test]
fn a_push_to_our_own_receiver_arrives_whole() {
    let (a, b) = air();
    let data: Vec<u8> = (0..3000u32).map(|i| (i * 7 + i / 256) as u8).collect();
    let lines = Arc::new(Mutex::new(Vec::new()));
    let opts_rx = Options {
        seed: 2,
        log: log(&lines, "rx"),
        raw: false,
    };
    let rx = std::thread::spawn(move || {
        let mut kept = Vec::new();
        let r = irda::receive(b, Duration::from_secs(60), opts_rx, &mut |name: &str, body: &[u8]| {
            kept.push((String::from(name), body.to_vec()));
            Ok(format!("kept/{name}"))
        });
        (r, kept)
    });
    let opts_tx = Options {
        seed: 1,
        log: log(&lines, "tx"),
        raw: false,
    };
    let sent = irda::send(a, &data, "pictures/test.bin", Duration::from_secs(60), 1024, opts_tx);
    let (got, kept) = rx.join().unwrap();
    let text = lines.lock().unwrap().join("\n");
    let sent = sent.unwrap_or_else(|e| panic!("send: {e}\n{text}"));
    let got = got.unwrap_or_else(|e| panic!("receive: {e}\n{text}"));
    // the OBEX limit of 1,024: the headers alone, then 1,018 + 1,018 + 964 bytes of body
    assert_eq!(
        sent.sent,
        Some(Sent {
            name: String::from("pictures/test.bin"),
            bytes: 3000,
            packets: 4
        })
    );
    assert_eq!(
        sent.phone_nickname,
        irda::NICKNAME,
        "the far end's discovery information"
    );
    assert_eq!(got.phone_nickname, irda::NICKNAME);
    assert_eq!(got.received.len(), 1, "{text}");
    let o = &got.received[0];
    assert_eq!(o.name, "pictures/test.bin");
    assert_eq!((o.bytes, o.length), (3000, Some(3000)));
    assert_eq!(o.kind.as_deref(), Some("application/octet-stream"));
    assert_eq!(o.path, "kept/pictures/test.bin");
    assert_eq!(o.body, data);
    assert_eq!(kept.len(), 1);
    assert_eq!(kept[0].1, data);
    // the stack's steps, in the log (`who   t.ttt .. what`)
    for (who, want) in [
        ("tx", ".. found "),
        (
            "rx",
            ".. IAS: GetValueByClass('OBEX', 'IrDA:TinyTP:LsapSel') -> 01 00 00 00 05",
        ),
        ("tx", ".. OBEX CONNECT: 0xa0, the phone takes 8192-byte packets"),
        (
            "rx",
            ".. OBEX PUT 'pictures/test.bin': 3000 byte(s) -> kept/pictures/test.bin",
        ),
        (
            "tx",
            ".. OBEX PUT 'pictures/test.bin': 3000 byte(s) in 4 packet(s): success",
        ),
    ] {
        assert!(
            text.lines().any(|l| l.starts_with(who) && l.contains(want)),
            "no {who} {want:?} in the log:\n{text}"
        );
    }
}

#[test]
fn nobody_on_the_air_is_a_timeout() {
    let (a, _b) = air();
    let r = irda::send(
        a,
        b"x",
        "x.txt",
        Duration::from_millis(100),
        1024,
        Options {
            seed: 3,
            log: None,
            raw: false,
        },
    );
    match r {
        Err(irda::Error::Timeout(s)) => assert_eq!(s, "no device answered the discovery (is infrared on?)"),
        other => panic!("{other:?}"),
    }
}
