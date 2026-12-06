// SPDX-License-Identifier: MPL-2.0

//! The FBUS script against a scripted PC end and cable. `tests/tests/fbus_script.rs` runs it with the real ACCIF and PC
//! end, and the arguments' parse (`ngfxe-args`), against values recorded on the reference implementation.

mod support;

use ngfxe_emu_proto::options::{FbusScript, FbusSend, FbusUntil, FbusWalk};
use ngfxe_emu_script::fbus::{FbusDriver, FbusPc, FbusReceived, PcCounts, PcMsg};
use ngfxe_emu_script::uart::HostUart;

use support::lines;

fn send(at: u64, msg_type: u8, payload: &[u8]) -> FbusSend {
    FbusSend {
        at,
        msg_type,
        payload: payload.to_vec(),
    }
}

#[test]
fn the_options_become_the_script() {
    let opts = FbusScript {
        sends: vec![
            send(5, 1, &[0xAA]),
            send(3, 2, &[0xBB]),
            send(5, 3, &[0xCC]),
            send(3, 4, &[0xDD]),
        ],
        until: Some(FbusUntil {
            msg_type: 0x6D,
            msg_id: 0x15,
            grace: 1_000_000,
        }),
        walk: Some(FbusWalk { at: 60, id: 0x0002 }),
    };
    let s = FbusDriver::new(&opts, false);
    let tys: Vec<u8> = s.send.iter().map(|e| e.msg_type).collect();
    assert_eq!(tys, [2, 4, 1, 3], "time order, equal steps in the order given");
    assert_eq!(
        s.until,
        Some(FbusUntil {
            msg_type: 0x6D,
            msg_id: 0x15,
            grace: 1_000_000
        })
    );
    assert!(s.walk.on);
    assert_eq!((s.walk.at, s.walk.id.as_slice()), (60, &[0x0002][..]));
    // `--fbus-log` alone: nothing to send, nothing to wait for
    let log = FbusDriver::new(&FbusScript::default(), false);
    assert!(log.send.is_empty() && log.until.is_none() && !log.walk.on && !log.done(u64::MAX));
}

/// A PC end that hands over scripted messages, each from `src`, and records what it is asked to send.
#[derive(Default)]
struct Pc {
    inbox: Vec<(u8, Vec<u8>, bool)>,
    src: u8,
    sent: Vec<(u8, Vec<u8>)>,
    full_after: usize,
}

impl FbusPc for Pc {
    fn send(&mut self, ty: u8, msg: &[u8], preamble: u32) -> bool {
        assert_eq!(preamble, 16);
        if self.full_after != 0 && self.sent.len() >= self.full_after {
            return false;
        }
        self.sent.push((ty, msg.to_vec()));
        true
    }
    fn receive(&mut self, bytes: &[u8], on_msg: &mut dyn FnMut(&PcMsg<'_>)) {
        assert!(!bytes.is_empty());
        for (ty, data, broadcast) in core::mem::take(&mut self.inbox) {
            on_msg(&PcMsg {
                ty,
                src: self.src,
                data: &data,
                broadcast,
            });
        }
    }
    fn to_phone(&mut self, out: &mut [u8]) -> usize {
        assert_eq!(out.len(), 64);
        0
    }
    fn counts(&self) -> PcCounts {
        PcCounts {
            msgs_sent: self.sent.len() as u32,
            ..PcCounts::default()
        }
    }
}

/// A cable whose phone sends the bytes the test puts in `rx`.
#[derive(Default)]
struct Cable {
    rx: Vec<u8>,
}

impl HostUart for Cable {
    fn host_recv(&mut self, out: &mut [u8]) -> usize {
        let n = self.rx.len().min(out.len());
        out[..n].copy_from_slice(&self.rx[..n]);
        self.rx.drain(..n);
        n
    }
    fn host_send(&mut self, bytes: &[u8]) -> usize {
        bytes.len()
    }
    fn host_pending(&self) -> u32 {
        0
    }
}

#[test]
fn the_pump_prints_the_recorded_lines() {
    let opts = FbusScript {
        sends: vec![send(0, 0x1B, &[0, 1, 2, 3]), send(0, 0x1C, &[5])],
        until: Some(FbusUntil {
            msg_type: 0x1B,
            msg_id: 0x01,
            grace: 1000,
        }),
        walk: None,
    };
    let mut s = FbusDriver::new(&opts, false);
    let mut pc = Pc {
        full_after: 1,
        ..Pc::default()
    };
    let mut cable = Cable::default();
    let mut out = Vec::new();
    s.pump(&mut pc, &mut cable, 0, &mut out);
    pc.inbox.push((0x1B, vec![0x01, 0x37, 0x00, 0x01, 0x00, 0x01], true));
    pc.inbox.push((0x1B, vec![0x01, 0x37, 0x00, 0x01, 0x00, 0x01], false));
    cable.rx.push(0x1E);
    s.pump(&mut pc, &mut cable, 256, &mut out);
    assert!(!s.done(1255) && s.done(1256));
    assert_eq!(
        lines(&out),
        [
            "FBUS >> @0 type 0x1B to 0x00  4 bytes: 00 01 02 03",
            "FBUS >> @0 type 0x1C REFUSED (queue full)",
            "FBUS << @256 type 0x1B from 0x00  6 bytes: 01 37 00 01 00 01  (broadcast)",
            "FBUS << @256 type 0x1B from 0x00  6 bytes: 01 37 00 01 00 01",
            "FBUS until 0x1B:0x01 matched @256 -- stopping at 1256",
        ]
    );
    assert_eq!(
        s.report(&pc.counts()),
        "fbus-host sent 1 msg(s) in 0 frame(s), 0 ack(s); received 0 msg(s), 0 broadcast, 0 ack(s), 0 error(s); \
         --fbus-until MATCHED"
    );
    // quiet: the same, counted and unprinted
    let mut q = FbusDriver::new(
        &FbusScript {
            sends: vec![send(0, 0x1B, &[0])],
            ..FbusScript::default()
        },
        true,
    );
    let mut out = Vec::new();
    q.pump(&mut Pc::default(), &mut Cable::default(), 0, &mut out);
    assert!(out.is_empty());
    assert_eq!(q.next, 1);
}

/// The line a message received prints, from its data alone.
fn line_of(r: &FbusReceived) -> String {
    let bytes: String = r.bytes.iter().map(|b| format!(" {b:02X}")).collect();
    format!(
        "FBUS << @{} type 0x{:02X} from 0x{:02X}  {} bytes:{bytes}{}",
        r.at,
        r.ty,
        r.src,
        r.bytes.len(),
        if r.broadcast { "  (broadcast)" } else { "" }
    )
}

/// With `keep`, each message received is kept as the data its `FBUS <<` line prints (step, type, sender, payload,
/// broadcast), in print order, printed or not; without it, none is.
#[test]
fn a_message_received_is_kept_as_its_line_prints_it() {
    let inbox = || {
        vec![
            (0x15, vec![0x00, 0x39, 0x00, 0xC0, 0x01, 0x04], true),
            (0x6D, vec![0x01, 0x40, 0x00, 0x45, 0x01, 0x00], false),
            (0x1B, vec![0x7F], false),
        ]
    };
    let run = |quiet: bool, keep: bool| {
        let mut s = FbusDriver::new(&FbusScript::default(), quiet);
        s.keep = keep;
        let mut pc = Pc {
            inbox: inbox(),
            src: 0x10,
            ..Pc::default()
        };
        let mut cable = Cable { rx: vec![0x1E] };
        let mut out = Vec::new();
        s.pump(&mut pc, &mut cable, 512, &mut out);
        (
            s.received,
            lines(&out).into_iter().map(String::from).collect::<Vec<_>>(),
        )
    };
    let (kept, printed) = run(false, true);
    assert_eq!(
        kept,
        [
            FbusReceived {
                at: 512,
                ty: 0x15,
                src: 0x10,
                bytes: vec![0x00, 0x39, 0x00, 0xC0, 0x01, 0x04],
                broadcast: true,
            },
            FbusReceived {
                at: 512,
                ty: 0x6D,
                src: 0x10,
                bytes: vec![0x01, 0x40, 0x00, 0x45, 0x01, 0x00],
                broadcast: false,
            },
            FbusReceived {
                at: 512,
                ty: 0x1B,
                src: 0x10,
                bytes: vec![0x7F],
                broadcast: false,
            },
        ]
    );
    assert_eq!(kept.iter().map(line_of).collect::<Vec<_>>(), printed);
    assert_eq!(
        printed.first().map(String::as_str),
        Some("FBUS << @512 type 0x15 from 0x10  6 bytes: 00 39 00 C0 01 04  (broadcast)")
    );
    // quiet: nothing printed, the same kept
    assert_eq!(run(true, true), (kept, Vec::new()));
    // not kept: printed, nothing kept
    assert_eq!(run(false, false), (Vec::new(), printed));
}

#[test]
fn a_replug_drops_what_left_the_phone() {
    let opts = FbusScript {
        sends: vec![
            send(100, 0x6D, &[0, 1, 0, 0x44]),
            send(1000, 0x6D, &[0, 1, 0, 0x45]),
            send(1500, 0x6D, &[0, 1, 0, 0x46]),
        ],
        ..FbusScript::default()
    };
    let mut s = FbusDriver::new(&opts, false);
    let mut cable = Cable { rx: vec![0; 300] };
    let r = s.replug(&mut cable, 1000);
    assert_eq!((r.sends_history, r.bytes_dropped), (2, 300));
    assert_eq!(
        r.line(1000),
        "restored  the FBUS cable is re-plugged at step 1000: a snapshot carries the phone, not the PC, whose side \
         starts afresh -- 2 scripted send(s) at or before it are history, 300 byte(s) the phone had sent are not the \
         new PC's"
    );
    let mut pc = Pc::default();
    let mut out = Vec::new();
    s.pump(&mut pc, &mut cable, 1280, &mut out);
    assert!(pc.sent.is_empty(), "the history is not sent");
    s.pump(&mut pc, &mut cable, 1536, &mut out);
    assert_eq!(pc.sent, [(0x6D, vec![0x00, 0x01, 0x00, 0x46])]);
    assert_eq!(s.next, 3);
}
