// SPDX-License-Identifier: MPL-2.0

//! The FBUS script on the Rust models (the phone's UART `ngfxe-ip-upp`'s ACCIF, the PC `ngfxe-pc`'s scripted end in
//! gnokii's dialect), held to numbers recorded on the reference implementation: a measuring harness's flows line for
//! line (every `FBUS` and `FS` line, the counters, the drained bytes), and `ngfxe-args`' parse of 48 specs.
//!
//! The recorded numbers are constants, so every tier runs these. The ACCIF is driven as the harness drove the
//! reference's: each access through the device bracket at its time, the device phase at the clock the test sets.

use ngfxe_args::values;
use ngfxe_device_bench::NullSink;
use ngfxe_emu_bus::Device;
use ngfxe_emu_core::{
    Access, AccessAttrs, AccessCtx, AccessKind, AddrSpace, Ctx, Diag, MasterId, Origin, Stream, Time, Width,
};
use ngfxe_emu_proto::options::FbusScript;
use ngfxe_emu_script::fbus::pc::ScriptedPc;
use ngfxe_emu_script::fbus::{FbusDriver, FbusPc, PcCounts, PcMsg};
use ngfxe_emu_script::uart::HostUart;
use ngfxe_ip_upp::accif::Accif;
use ngfxe_ip_upp::clock::{MASTER_PER_TICK, SYSCLK_HZ};
use ngfxe_node_upp::wiring;
use ngfxe_phonet::fbus::{DEV_PC, DEV_PHONE, Dialect, FRAME_ID, FbusTx};

/// A register access as the measuring harness made one.
#[derive(Clone, Copy, Debug)]
struct Acc {
    now: u64,
    off: u32,
    size: u8,
    value: u32,
    write: bool,
}

/// A read of `size` bytes at `off`, at `now` (the harness's `pc` is unused).
fn rd(now: u64, off: u32, size: u8, _pc: u32) -> Acc {
    Acc {
        now,
        off,
        size,
        value: 0,
        write: false,
    }
}

/// A write.
fn wr(now: u64, off: u32, size: u8, value: u32, _pc: u32) -> Acc {
    Acc {
        write: true,
        value,
        ..rd(now, off, size, 0)
    }
}

/// The ACCIF on its own context, as the harness built it (`accif::new` at 26 MHz, the UART on the machine's clock).
struct Uart {
    cx: Ctx,
    fab: NullSink,
    dev: Accif,
}

impl Uart {
    fn new() -> Uart {
        Uart {
            cx: Ctx::new("ngx-accif"),
            fab: NullSink,
            dev: Accif::new(&wiring::accif(SYSCLK_HZ)),
        }
    }

    /// One access through the device bracket at its time, masked to its width.
    fn access(&mut self, a: &Acc) -> u32 {
        self.cx.now = a.now;
        let ac = AccessCtx {
            master: MasterId::MCU,
            origin: Origin {
                pc: 0,
                lr: 0x0100_0000,
                mode: 0x13,
            },
            attrs: AccessAttrs::CPU,
            // an access carries master time on a UPP board
            time: Time(a.now * MASTER_PER_TICK),
        };
        let kind = if a.write { AccessKind::Write } else { AccessKind::Read };
        let ca = Access::new(
            &ac,
            AddrSpace::Data,
            a.off,
            Width::from_bytes(a.size).expect("an access of 1, 2 or 4 bytes"),
            kind,
        );
        let dev = &mut self.dev;
        if a.write {
            let v = a.value;
            self.cx.bracket(true, &mut self.fab, |fx| dev.write(&ca, v, fx));
            0
        } else {
            let v = self.cx.bracket(false, &mut self.fab, |fx| dev.read(&ca, fx));
            match a.size {
                1 => v & 0xFF,
                2 => v & 0xFFFF,
                _ => v,
            }
        }
    }

    /// The device phase at `now`, then what fell due.
    fn tick(&mut self, now: u64) {
        self.cx.now = now;
        self.dev.tick(&mut self.cx.fx, now);
        let _ = self.cx.run_due(|_, _| {});
        self.cx.drain(&mut self.fab);
    }
}

/// The PC end: the Rust `ScriptedPc` behind the script's port.
struct Pc(ScriptedPc);

impl Pc {
    fn new() -> Pc {
        Pc(ScriptedPc::new(DEV_PC, Dialect::Gnokii))
    }
}

impl FbusPc for Pc {
    fn send(&mut self, ty: u8, msg: &[u8], preamble: u32) -> bool {
        self.0.send(ty, msg, preamble)
    }
    fn receive(&mut self, bytes: &[u8], on_msg: &mut dyn FnMut(&PcMsg<'_>)) {
        self.0.from_phone(bytes, &mut |m| {
            on_msg(&PcMsg {
                ty: m.ty,
                src: m.src,
                data: m.data,
                broadcast: m.broadcast,
            });
        });
    }
    fn to_phone(&mut self, out: &mut [u8]) -> usize {
        self.0.to_phone(out) as usize
    }
    fn counts(&self) -> PcCounts {
        let h = &self.0;
        PcCounts {
            msgs_sent: h.n_msgs_sent,
            frames_sent: h.n_frames_sent,
            acks_sent: h.n_acks_sent,
            msgs_rx: h.n_msgs_rx,
            bcast_rx: h.n_bcast_rx,
            acks_rx: h.n_acks_rx,
            rx_errors: h.n_rx_errors,
        }
    }
}

/// The phone: the ACCIF, its host side the script's cable.
struct Phone {
    acc: Uart,
    now: u64,
}

impl HostUart for Phone {
    fn host_recv(&mut self, out: &mut [u8]) -> usize {
        self.acc.dev.host_recv(out)
    }
    fn host_send(&mut self, bytes: &[u8]) -> usize {
        self.acc.dev.host_send(bytes)
    }
    fn host_pending(&self) -> u32 {
        self.acc.dev.host_pending()
    }
}

impl Phone {
    /// A fresh ACCIF, the clock at 1000 ticks.
    fn fresh() -> Phone {
        Phone {
            acc: Uart::new(),
            now: 1000,
        }
    }

    /// The phone transmits: one FTXR word (two bytes) at a time, each gone from the pin one word-time later.
    fn sends(&mut self, p: &[u8]) {
        for w in p.chunks_exact(2) {
            self.acc
                .access(&wr(self.now, 0x00, 2, (u32::from(w[0]) << 8) | u32::from(w[1]), 0));
            self.now += 2 * self.acc.dev.byte_ticks() + 1;
            self.acc.tick(self.now);
        }
    }

    /// One message to the PC in Gammu's dialect; returns its bytes on the wire.
    fn message(&mut self, dest: u8, ty: u8, payload: &[u8]) -> usize {
        let mut tx = FbusTx::new(FRAME_ID, dest, DEV_PHONE, Dialect::Gammu);
        let mut wire = vec![0u8; 4096];
        let (n, _) = tx.encode_message(&mut wire, ty, payload);
        assert!(n > 0 && n % 2 == 0);
        self.sends(&wire[..n as usize]);
        n as usize
    }

    /// The phone's driver reads what the host put on its RX line, a byte per read after the UART moved it.
    fn drain_rx(&mut self) -> u32 {
        let mut n = 0;
        while self.acc.dev.host_pending() != 0 && n <= 100_000 {
            self.now += self.acc.dev.byte_ticks() + 1;
            self.acc.tick(self.now);
            let _ = self.acc.access(&rd(self.now, 0x02, 2, 0));
            n += 1;
        }
        n
    }
}

fn lines(out: &mut Vec<Diag>) -> Vec<String> {
    core::mem::take(out)
        .into_iter()
        .map(|d| match d {
            Diag::Line {
                stream: Stream::Stdout,
                text,
            } => text,
            other => panic!("{other:?}"),
        })
        .collect()
}

/// The harness's COUNTS line.
fn counts(pc: &Pc, s: &FbusDriver, phone: &Phone) -> String {
    let c = pc.counts();
    format!(
        "sent={} frames={} acks={} rx={} bcast={} acks_rx={} errors={} next={} pending={}",
        c.msgs_sent,
        c.frames_sent,
        c.acks_sent,
        c.msgs_rx,
        c.bcast_rx,
        c.acks_rx,
        c.rx_errors,
        s.next,
        phone.acc.dev.host_pending()
    )
}

const REPLY: [u8; 6] = [0x01, 0x37, 0x00, 0x01, 0x00, 0x01];

/// The script the options give, each spec parsed as `ngfxe run` parses it (`ngfxe-args`' value grammars).
fn script(sends: &[&str], until: Option<&str>, walk: Option<&str>, quiet: bool) -> FbusDriver {
    let opts = FbusScript {
        sends: sends.iter().map(|s| values::fbus_send(s).unwrap()).collect(),
        until: until.map(|u| values::fbus_until(u).unwrap()),
        walk: walk.map(|w| values::fbus_walk(w).unwrap()),
    };
    FbusDriver::new(&opts, quiet)
}

/// The phone's message is heard and ACKed; after a re-plug the bytes already sent are dropped, sends at or before the
/// re-plug are history and not sent, and a later send goes out when due.
#[test]
fn fbus_script_cases() {
    // --- 1. no re-plug: the phone's message is heard and acked
    let mut phone = Phone::fresh();
    let n = phone.message(DEV_PC, 0x1B, &REPLY);
    assert_eq!(n, 16);
    assert_eq!(phone.acc.dev.n_tx_bytes, 16);
    let (mut s, mut pc, mut out) = (script(&[], None, None, true), Pc::new(), Vec::new());
    s.pump(&mut pc, &mut phone, 256, &mut out);
    assert_eq!((pc.0.n_msgs_rx, pc.0.n_acks_sent), (1, 1));

    // --- 2. re-plugged: the same bytes are not the new PC's
    let mut phone = Phone::fresh();
    let n = phone.message(DEV_PC, 0x1B, &REPLY);
    assert_eq!(phone.acc.dev.host_send(&[0x55; 3]), 3, "on the RX line already");
    let (mut s, mut pc) = (
        script(
            &["100:6D:00010044", "1000:6D:00010045", "1500:6D:00010046"],
            None,
            None,
            true,
        ),
        Pc::new(),
    );
    let rp = s.replug(&mut phone, 1000);
    assert_eq!(rp.bytes_dropped as usize, n);
    assert_eq!(rp.sends_history, 2, "100 and 1000: at or before");
    assert_eq!(phone.acc.dev.host_pending(), 3, "the UART's: kept");
    s.pump(&mut pc, &mut phone, 1280, &mut out);
    assert_eq!(
        (pc.0.n_msgs_rx, pc.0.n_rx_errors, pc.0.n_acks_sent, pc.0.n_msgs_sent),
        (0, 0, 0, 0),
        "nothing from before; the history is not sent"
    );
    s.pump(&mut pc, &mut phone, 1536, &mut out);
    assert_eq!(pc.0.n_msgs_sent, 1, "1500's, when due");
    assert_eq!(s.next, 3);
}

/// The harness's flows 1–6 print and count as the reference's FBUS script did: no re-plug, a re-plug, `--fbus-until`'s
/// stop, the FileManager walk (a directory, a child queued once, a refusal, a request with no reply), a queue that
/// fills, a broadcast.
#[test]
fn the_measured_flows() {
    // 1. no re-plug, printed
    let mut phone = Phone::fresh();
    assert_eq!(phone.message(DEV_PC, 0x1B, &REPLY), 16);
    let (mut s, mut pc, mut out) = (script(&[], None, None, false), Pc::new(), Vec::new());
    s.pump(&mut pc, &mut phone, 256, &mut out);
    assert_eq!(
        lines(&mut out),
        ["FBUS << @256 type 0x1B from 0x00  6 bytes: 01 37 00 01 00 01"]
    );
    assert_eq!(
        counts(&pc, &s, &phone),
        "sent=0 frames=0 acks=1 rx=1 bcast=0 acks_rx=0 errors=0 next=0 pending=10"
    );

    // 2. re-plug, printed
    let mut phone = Phone::fresh();
    phone.message(DEV_PC, 0x1B, &REPLY);
    phone.acc.dev.host_send(&[0x55; 3]);
    let (mut s, mut pc) = (
        script(
            &["100:6D:00010044", "1000:6D:00010045", "1500:6D:00010046"],
            None,
            None,
            false,
        ),
        Pc::new(),
    );
    let rp = s.replug(&mut phone, 1000);
    assert_eq!((rp.sends_history, rp.bytes_dropped), (2, 16));
    assert_eq!(
        counts(&pc, &s, &phone),
        "sent=0 frames=0 acks=0 rx=0 bcast=0 acks_rx=0 errors=0 next=2 pending=3"
    );
    s.pump(&mut pc, &mut phone, 1280, &mut out);
    assert_eq!(
        counts(&pc, &s, &phone),
        "sent=0 frames=0 acks=0 rx=0 bcast=0 acks_rx=0 errors=0 next=2 pending=3"
    );
    s.pump(&mut pc, &mut phone, 1536, &mut out);
    assert_eq!(
        lines(&mut out),
        ["FBUS >> @1536 type 0x6D to 0x00  4 bytes: 00 01 00 46"]
    );
    assert_eq!(
        counts(&pc, &s, &phone),
        "sent=1 frames=1 acks=0 rx=0 bcast=0 acks_rx=0 errors=0 next=3 pending=33"
    );
    assert_eq!(
        s.report(&pc.counts()),
        "fbus-host sent 1 msg(s) in 1 frame(s), 0 ack(s); received 0 msg(s), 0 broadcast, 0 ack(s), 0 error(s)"
    );

    // 3. --fbus-until
    let mut phone = Phone::fresh();
    let (mut s, mut pc) = (script(&["0:1B:00010203"], Some("1B:01:1000"), None, false), Pc::new());
    s.pump(&mut pc, &mut phone, 0, &mut out);
    assert_eq!(phone.drain_rx(), 30);
    phone.message(DEV_PC, 0x1B, &REPLY);
    s.pump(&mut pc, &mut phone, 256, &mut out);
    assert_eq!((s.done(1255), s.done(1256)), (false, true));
    phone.message(DEV_PC, 0x1B, &REPLY);
    s.pump(&mut pc, &mut phone, 512, &mut out);
    assert_eq!(
        lines(&mut out),
        [
            "FBUS >> @0 type 0x1B to 0x00  4 bytes: 00 01 02 03",
            "FBUS << @256 type 0x1B from 0x00  6 bytes: 01 37 00 01 00 01",
            "FBUS until 0x1B:0x01 matched @256 -- stopping at 1256",
            "FBUS << @512 type 0x1B from 0x00  6 bytes: 01 37 00 01 00 01",
        ]
    );
    assert_eq!(
        counts(&pc, &s, &phone),
        "sent=1 frames=1 acks=2 rx=2 bcast=0 acks_rx=0 errors=0 next=1 pending=18"
    );
    assert_eq!(
        s.report(&pc.counts()),
        "fbus-host sent 1 msg(s) in 1 frame(s), 2 ack(s); received 2 msg(s), 0 broadcast, 0 ack(s), 0 error(s); \
         --fbus-until MATCHED"
    );

    // 4. the FileManager walk
    let mut phone = Phone::fresh();
    let (mut s, mut pc) = (script(&[], None, Some("256"), false), Pc::new());
    s.pump(&mut pc, &mut phone, 0, &mut out);
    assert!(!s.walk.busy);
    s.pump(&mut pc, &mut phone, 256, &mut out);
    assert_eq!((s.walk.busy, s.walk.cur, phone.drain_rx()), (true, 0x0001, 36));
    // the 0x15 reply for 0x0001: a directory "Perm\x01", children 0x0002, 0x0009 (a two-word id), 0x0001 again
    let mut d = vec![0u8; 400];
    d[..5].copy_from_slice(&[0x00, 0x01, 0x00, 0x15, 0x01]);
    for (k, &c) in b"Perm\x01".iter().enumerate() {
        d[10 + 2 * k + 1] = c;
    }
    let o = 10;
    d[o + 0xD0..o + 0xE4].copy_from_slice(&[
        0, 0, 0x12, 0x34, 0xAB, 0xCD, 0x00, 0x07, 0, 0, 0, 2, 0x11, 0x22, 0x00, 0x00, 0, 0, 0x80, 0x01,
    ]);
    let kids = [0u8, 1, 0x00, 0x02, 0, 2, 0xFF, 0xFF, 0x00, 0x09, 0, 1, 0x00, 0x01];
    let c = 10 + 0xE8;
    let kids_len = 8 + kids.len();
    d[c..c + 8].copy_from_slice(&[0, 0, 0, kids_len as u8, 0, 0, 0, 3]);
    d[c + 8..c + 8 + kids.len()].copy_from_slice(&kids);
    d.truncate(10 + 0xE8 + kids_len);
    phone.message(DEV_PC, 0x6D, &d);
    s.pump(&mut pc, &mut phone, 512, &mut out);
    assert_eq!((s.walk.busy, s.walk.id.len(), s.walk.next), (true, 3, 2));
    s.pump(&mut pc, &mut phone, 768, &mut out);
    assert_eq!((s.walk.busy, s.walk.cur, phone.drain_rx()), (true, 0x0002, 64));
    phone.message(DEV_PC, 0x6D, &[0x00, 0x01, 0x00, 0x15, 0x02, 0, 0, 0]);
    s.pump(&mut pc, &mut phone, 1024, &mut out);
    s.pump(&mut pc, &mut phone, 1280, &mut out);
    assert_eq!((s.walk.busy, s.walk.cur, phone.drain_rx()), (true, 0x0009, 48));
    s.pump(&mut pc, &mut phone, 1280 + 100_000_000, &mut out);
    s.pump(&mut pc, &mut phone, 1280 + 100_000_001, &mut out);
    assert!(!s.walk.busy && s.done(0));
    s.pump(&mut pc, &mut phone, 1280 + 100_000_002, &mut out);
    let hex: Vec<String> = d.iter().map(|b| format!("{b:02X}")).collect();
    assert_eq!(
        lines(&mut out),
        [
            format!("FBUS << @512 type 0x6D from 0x00  264 bytes: {}", hex.join(" ")),
            String::from(
                "FS  0x0001 <- 0x0000  dir  'Perm?'  size 4660  type 00000002  data 07:ABCD  attrs 00008001  children 3"
            ),
            String::from("FBUS << @1024 type 0x6D from 0x00  8 bytes: 00 01 00 15 02 00 00 00"),
            String::from("FS  0x0002  status 0x02 (8 bytes)"),
            String::from("FS  0x0009  no reply"),
            String::from("FS  walk done @100001280: 1 dir(s), 0 file(s), 0 byte(s), 2 error(s)"),
        ]
    );
    assert_eq!(
        counts(&pc, &s, &phone),
        "sent=3 frames=3 acks=4 rx=2 bcast=0 acks_rx=0 errors=0 next=0 pending=0"
    );
    assert_eq!(
        s.report(&pc.counts()),
        "fbus-host sent 3 msg(s) in 3 frame(s), 4 ack(s); received 2 msg(s), 0 broadcast, 0 ack(s), 0 error(s)"
    );

    // 5. the queue fills: seven 1 KiB messages fit, nine are refused
    let mut phone = Phone::fresh();
    let specs: Vec<String> = (0..16u32)
        .map(|k| {
            let payload: String = (0..1024u32).map(|b| format!("{:02X}", (b + k) & 0xFF)).collect();
            format!("7:{:02X}:{payload}", 0x40 + k)
        })
        .collect();
    let specs: Vec<&str> = specs.iter().map(String::as_str).collect();
    let (mut s, mut pc) = (script(&specs, None, None, false), Pc::new());
    s.pump(&mut pc, &mut phone, 256, &mut out);
    let got = lines(&mut out);
    assert_eq!(got.len(), 16);
    for (k, l) in got.iter().enumerate() {
        if k < 7 {
            assert!(l.starts_with(&format!("FBUS >> @256 type 0x{:02X} to 0x00  1024 bytes: ", 0x40 + k)));
        } else {
            assert_eq!(*l, format!("FBUS >> @256 type 0x{:02X} REFUSED (queue full)", 0x40 + k));
        }
    }
    assert_eq!(
        counts(&pc, &s, &phone),
        "sent=7 frames=63 acks=0 rx=0 bcast=0 acks_rx=0 errors=0 next=16 pending=64"
    );

    // 6. a broadcast: printed, never matched
    let mut phone = Phone::fresh();
    let (mut s, mut pc) = (script(&[], Some("1B:01"), None, false), Pc::new());
    phone.message(0xFF, 0x1B, &REPLY);
    s.pump(&mut pc, &mut phone, 256, &mut out);
    assert_eq!(
        lines(&mut out),
        ["FBUS << @256 type 0x1B from 0x00  6 bytes: 01 37 00 01 00 01  (broadcast)"]
    );
    assert_eq!(
        counts(&pc, &s, &phone),
        "sent=0 frames=0 acks=0 rx=0 bcast=1 acks_rx=0 errors=0 next=0 pending=0"
    );
    assert_eq!(
        s.report(&pc.counts()),
        "fbus-host sent 0 msg(s) in 0 frame(s), 0 ack(s); received 0 msg(s), 1 broadcast, 0 ack(s), 0 error(s); \
         --fbus-until NOT matched"
    );
}

/// A spec and what the reference's parser made of it: `None` where it answered `ERR_FORMAT`.
type Case<T> = (&'static str, Option<T>);

/// `(spec, (at, type, payload))`.
const SEND_SPECS: &[Case<(u64, u8, &str)>] = &[
    ("100:6D:00010044", Some((100, 0x6D, "00010044"))),
    ("1000:6d:00 01.00-45", Some((1000, 0x6D, "00010045"))),
    ("1.5K:1B:0102", Some((1500, 0x1B, "0102"))),
    ("60M:6D:0001004", None),
    ("60M:6D:", None),
    ("60M:6D", None),
    ("60M:100:00", None),
    ("60M:x:00", None),
    ("x:6D:00", None),
    ("60M6D:00", None),
    ("60M:0x6D:0001", Some((60_000_000, 0x6D, "0001"))),
    (" 5:6D:00", Some((5, 0x6D, "00"))),
    ("5: 6D:00", Some((5, 0x6D, "00"))),
    ("5:6D: 00", Some((5, 0x6D, "00"))),
    ("5:6D:0g", None),
    ("-1:6D:00", None),
    ("5:-1:00", None),
    ("5:6D:0001 ", Some((5, 0x6D, "0001"))),
    ("1e30:6D:00", Some((9_223_372_036_854_775_808, 0x6D, "00"))),
    ("nan:6D:00", Some((9_223_372_036_854_775_808, 0x6D, "00"))),
    ("5k:6d:aabbcc", Some((5000, 0x6D, "AABBCC"))),
    ("5:+6D:00", Some((5, 0x6D, "00"))),
    ("0x10:6D:00", Some((16, 0x6D, "00"))),
];

/// `(spec, (type, msg, grace))`.
const UNTIL_SPECS: &[Case<(u8, u8, u64)>] = &[
    ("6D:15", Some((0x6D, 0x15, 5_000_000))),
    ("6D:15:1M", Some((0x6D, 0x15, 1_000_000))),
    ("6d:15:0", Some((0x6D, 0x15, 0))),
    ("6D:15:", None),
    ("6D", None),
    ("6D:", None),
    ("100:15", None),
    ("6D:100", None),
    ("6D:15:x", None),
    ("6D:15:1Mx", None),
    ("6D:15x", None),
    (" 6D:15", Some((0x6D, 0x15, 5_000_000))),
    ("6D: 15", Some((0x6D, 0x15, 5_000_000))),
    ("0x6D:0x15", Some((0x6D, 0x15, 5_000_000))),
    ("6D:15:1.5M", Some((0x6D, 0x15, 1_500_000))),
];

/// `(spec, (at, id))`.
const WALK_SPECS: &[Case<(u64, u16)>] = &[
    ("0", Some((0, 0x0001))),
    ("60M", Some((60_000_000, 0x0001))),
    ("60M:0002", Some((60_000_000, 0x0002))),
    ("60M:", None),
    ("60M:x", None),
    ("60M:10000", None),
    ("60M:ffff", Some((60_000_000, 0xFFFF))),
    ("x", None),
    ("60Mx", None),
    ("60M:2 ", None),
];

/// The parsed specs are what the reference's parser made of them.
#[test]
fn the_parsed_options_are_the_recorded_ones() {
    for &(spec, want) in SEND_SPECS {
        let got = values::fbus_send(spec).map(|e| {
            let hex: String = e.payload.iter().map(|b| format!("{b:02X}")).collect();
            (e.at, e.msg_type, hex)
        });
        assert_eq!(
            got,
            want.map(|(a, t, d)| (a, t, String::from(d))),
            "--fbus-send {spec:?}"
        );
    }
    for &(spec, want) in UNTIL_SPECS {
        let got = values::fbus_until(spec).map(|u| (u.msg_type, u.msg_id, u.grace));
        assert_eq!(got, want, "--fbus-until {spec:?}");
    }
    for &(spec, want) in WALK_SPECS {
        let got = values::fbus_walk(spec).map(|w| (w.at, w.id));
        assert_eq!(got, want, "--fbus-walk {spec:?}");
    }
    // sixteen sends, sorted by time (equal steps keep the order given)
    let specs: Vec<String> = (0..16u32).map(|k| format!("{}:6D:{k:02X}", 17 - k)).collect();
    let specs: Vec<&str> = specs.iter().map(String::as_str).collect();
    let s = script(&specs, None, None, true);
    let order: Vec<String> = s
        .send
        .iter()
        .map(|e| format!("{}:{:02X}", e.at, e.payload[0]))
        .collect();
    assert_eq!(
        order.join(" "),
        "2:0F 3:0E 4:0D 5:0C 6:0B 7:0A 8:09 9:08 10:07 11:06 12:05 13:04 14:03 15:02 16:01 17:00"
    );
}
