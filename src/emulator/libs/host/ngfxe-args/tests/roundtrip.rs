// SPDX-License-Identifier: MPL-2.0

//! Options to a command line and back, for random option sets: what the tests' renderer writes (`support/render.rs`,
//! every value as `--flag=value`) parses ([`native::parse_run`]) back to the same options, so every field has a flag
//! and every flag fills its field. Deterministic: proptest's seed, reported on a failure.

#[path = "support/render.rs"]
mod render;

use ngfxe_args::native;
use ngfxe_emu_proto::common::HostPath;
use ngfxe_emu_proto::options::{
    AbortAt, CellOptions, Content, FarSpeech, FbusScript, FbusSend, FbusUntil, FbusWalk, ImageSource, Internet,
    JedecId, MicOptions, MmioWindow, NetHost, NetHostEvent, NetTime, PdchCoding, PdchSlots, Rewind, SessionOptions,
    SettingsFormat, SnapEvent, SnapshotPoint, SpeechCodec, Watchdog,
};
use ngfxe_emu_proto::position::Notice;
use proptest::prelude::*;

/// A frontend's own flags, beside the session's.
#[derive(clap::Args, Debug, PartialEq, Eq)]
struct Front {
    #[arg(long)]
    json: bool,
    #[arg(long)]
    replay: Option<String>,
}

/// The generator's randomness, from proptest's seed: the test kit's SplitMix64, with the option sets' own draws.
struct Rng(ngfxe_testkit::Rng);

impl Rng {
    fn seeded(seed: u64) -> Rng {
        Rng(ngfxe_testkit::Rng::seeded(seed))
    }
    fn next(&mut self) -> u64 {
        self.0.u64()
    }
    fn below(&mut self, n: u64) -> u64 {
        self.0.below(n)
    }
    fn chance(&mut self, pct: u64) -> bool {
        self.0.chance(pct)
    }
    fn range(&mut self, lo: u64, hi: u64) -> u64 {
        self.0.range(lo, hi)
    }
    fn u64_any(&mut self) -> u64 {
        match self.below(4) {
            0 => self.below(10),
            1 => self.below(1 << 32),
            2 => self.next(),
            _ => [0, 1, u64::MAX, u64::MAX - 1, 1 << 53][self.below(5) as usize],
        }
    }
    /// A string a command line can carry as an argument: no NUL; sometimes empty, a leading dash, a comma, a colon,
    /// non-ASCII.
    fn text(&mut self, max: u64) -> String {
        const PIECES: &[&str] = &[
            "a", "Z", "0", "9", "-", "_", ".", "/", "\\", " ", ",", ":", "=", "@", "é", "ж", "*", "#",
        ];
        let n = self.below(max + 1);
        (0..n)
            .map(|_| PIECES[self.below(PIECES.len() as u64) as usize])
            .collect()
    }
    fn path(&mut self) -> HostPath {
        HostPath(self.text(12))
    }
    fn opt<T>(&mut self, pct: u64, f: impl FnOnce(&mut Rng) -> T) -> Option<T> {
        if self.chance(pct) { Some(f(self)) } else { None }
    }
}

/// Well-formed late spellings, which `ngfxe run`'s early checks need.
struct Valid;

impl Valid {
    fn sim(r: &mut Rng) -> String {
        ["mini", "none", "pin:", "pin:1234", "pin:12345678", "full", "full:1234"][r.below(7) as usize].to_owned()
    }
    fn battery(r: &mut Rng) -> String {
        ["0", "50", "50.0", " 50", "100", "0x32", "nan", "12.5"][r.below(8) as usize].to_owned()
    }
    fn adc(r: &mut Rng) -> String {
        ["", "12=0x300", "12=5 6=7", "1=1,2=2,", "13=1023"][r.below(5) as usize].to_owned()
    }
    fn fold_at(r: &mut Rng) -> String {
        ["1M", "1M,2M", " , 5 ,", "0x10 20"][r.below(4) as usize].to_owned()
    }
    fn keys(r: &mut Rng) -> String {
        ["250M:5", "1:1,2:2:3M", "", "5:charger", "0x10:power:26M"][r.below(5) as usize].to_owned()
    }
    fn sha(r: &mut Rng) -> String {
        if r.chance(50) { String::new() } else { "aB".repeat(32) }
    }
    fn addr(r: &mut Rng) -> String {
        ["0", "1234", "*:80", "localhost:5", "10.0.0.1:65535"][r.below(5) as usize].to_owned()
    }
}

fn digits(r: &mut Rng, n: u64) -> String {
    (0..n).map(|_| char::from(b'0' + r.below(10) as u8)).collect()
}

fn cell(r: &mut Rng) -> CellOptions {
    let mut c = CellOptions::default();
    if r.chance(50) {
        return c;
    }
    let name = |r: &mut Rng, cap: u64| {
        let n = r.range(1, cap - 1);
        (0..n).map(|_| char::from(b'A' + r.below(26) as u8)).collect::<String>()
    };
    c.on = r.chance(70);
    c.arfcn = r.range(1, 124) as u16;
    c.bsic = r.below(64) as u8;
    c.mnc3 = r.chance(30);
    c.mcc = r.below(1000) as u16;
    c.mnc = r.below(if c.mnc3 { 1000 } else { 100 }) as u16;
    c.lac = r.range(1, 0xFFFD) as u16;
    c.ci = r.below(0x1_0000) as u16;
    c.rxlev_dbm = -(r.range(20, 120) as i32);
    c.name = name(r, 32);
    c.short_name = name(r, 16);
    c.answer_ms = r.below(601) as u32 * 1000;
    c.gprs = r.chance(50);
    c.rac = r.below(256) as u8;
    c.air.ber_ppm = r.below(1_000_001) as u32;
    c.air.seed = r.below(0x8000_0000) as u32;
    c.air.speech = FarSpeech::ALL[r.below(3) as usize];
    c.air.codec = SpeechCodec::ALL[r.below(10) as usize];
    c.air.cs = PdchCoding::ALL[r.below(4) as usize];
    c.air.slots = PdchSlots::ALL[r.below(4) as usize];
    c.internet = Internet::ALL[r.below(3) as usize];
    c.content = Content::ALL[r.below(2) as usize];
    c.time.on = r.chance(70);
    if r.chance(50) {
        c.time.clock = Some(r.range(NetTime::CLOCK_MIN, NetTime::CLOCK_MAX));
    }
    c.time.zone_q = r.range(0, 104) as i8 - 48;
    c.time.dst = r.below(3) as u8;
    c.settings = r.chance(70);
    c.push = r.chance(20);
    c
}

fn host_event(r: &mut Rng) -> NetHostEvent {
    let from = |r: &mut Rng| {
        let plus = if r.chance(50) { "+" } else { "" };
        let n = r.range(1, 20);
        format!("{plus}{}", digits(r, n))
    };
    let what = match r.below(12) {
        4 => NetHost::HangupOf { peer: from(r) },
        5 => {
            let opens = r.chance(30);
            NetHost::Service {
                opens,
                url: format!(
                    "http{}://a.example/{}",
                    if r.chance(30) { "s" } else { "" },
                    digits(r, 3)
                ),
                text: if opens {
                    String::new()
                } else {
                    String::from("News: two")
                },
            }
        }
        6 => NetHost::Broadcast {
            topic: r.below(1000) as u16,
            language: String::from(["", "en", "uk"][r.below(3) as usize]),
            text: String::from("Rain: noon"),
        },
        7 => NetHost::Port {
            from: from(r),
            port: r.range(1, 0xFFFF) as u16,
            text: String::from("Your move: e4"),
        },
        8 => NetHost::Smart {
            from: from(r),
            kind: ngfxe_emu_proto::smart::Smart::Bookmark,
            content: String::from("http://a.operator:80/ News: two"),
        },
        9 => NetHost::Flash {
            from: from(r),
            text: String::from("Look up: now"),
        },
        10 => NetHost::Position {
            notice: Notice::ALL[r.below(3) as usize],
            from: from(r),
        },
        11 => NetHost::Time {
            clock: r.range(NetTime::CLOCK_MIN, NetTime::CLOCK_MAX),
            zone_q: r.below(105) as i8 - 48,
            dst: r.below(3) as u8,
            page: r.chance(50),
        },
        3 => NetHost::Settings {
            format: if r.chance(50) {
                SettingsFormat::Network
            } else {
                SettingsFormat::NAMED[r.below(4) as usize]
            },
        },
        0 => NetHost::Sms {
            from: from(r),
            text: {
                let mut t = r.text(40);
                t.truncate(160);
                t
            },
        },
        1 => NetHost::Call { from: from(r) },
        _ => NetHost::Hangup,
    };
    NetHostEvent { at: r.u64_any(), what }
}

/// A random option set a command line can say (`valid_late`: the late spellings well formed too).
fn options(r: &mut Rng, valid_late: bool) -> SessionOptions {
    let mut o = SessionOptions::default();
    let p = |r: &mut Rng| r.path();
    o.media.image = Some(if r.chance(50) {
        ImageSource::Firmware(p(r))
    } else {
        ImageSource::Flash(p(r))
    });
    o.media.ppm = r.opt(30, p);
    o.media.pmm = r.opt(30, p);
    if r.chance(30) {
        o.media.pmm_base = r.next() as u32;
    }
    o.media.nor_out = r.opt(30, p);
    o.media.expect_sha256 = r.opt(20, |r| if valid_late { Valid::sha(r) } else { r.text(8) });
    o.board.id = r.opt(30, |r| r.text(8)).filter(|b| b != "list");
    o.board.flash_id = r.opt(20, |r| JedecId {
        mfr: r.next() as u32,
        dev: r.next() as u32,
        ext: r.next() as u32,
    });
    o.board.lcd = r.opt(20, |r| r.text(8));
    o.net.cell = cell(r);
    for _ in 0..r.below(17) {
        let e = host_event(r);
        // the flag switches the push server on
        o.net.cell.push |= matches!(
            e.what,
            NetHost::Service { .. } | NetHost::Port { .. } | NetHost::Smart { .. } | NetHost::Flash { .. }
        );
        o.net.cell.broadcast |= matches!(e.what, NetHost::Broadcast { .. });
        o.net.cell.clock_again |= matches!(e.what, NetHost::Time { .. });
        o.net.host.push(e);
    }
    if r.chance(40) {
        o.sim.spec = if valid_late { Valid::sim(r) } else { r.text(10) };
    }
    o.battery.cell = r.opt(30, |r| if valid_late { Valid::battery(r) } else { r.text(6) });
    o.battery.adc = r.opt(30, |r| if valid_late { Valid::adc(r) } else { r.text(10) });
    o.camera.scene = r.opt(30, |r| r.text(8));
    o.mic = r.opt(20, |r| MicOptions { wav: r.path() });
    o.rtc.file = r.opt(30, p);
    if r.chance(40) {
        let mut f = FbusScript::default();
        for _ in 0..r.below(17) {
            let len = r.range(1, 40) as usize;
            f.sends.push(FbusSend {
                at: r.below((1 << 52) + 1),
                msg_type: r.next() as u8,
                payload: (0..len).map(|_| r.next() as u8).collect(),
            });
        }
        f.sends.sort_by_key(|s| s.at); // the script keeps them in step order, stable
        f.until = r.opt(50, |r| FbusUntil {
            msg_type: r.next() as u8,
            msg_id: r.next() as u8,
            grace: r.below((1 << 52) + 1),
        });
        f.walk = r.opt(50, |r| FbusWalk {
            at: r.below((1 << 52) + 1),
            id: r.next() as u16,
        });
        o.links.fbus_script = Some(f);
    } else {
        o.links.fbus_tcp = r.opt(30, |r| if valid_late { Valid::addr(r) } else { r.text(8) });
    }
    o.links.ir_tcp = r.opt(30, |r| if valid_late { Valid::addr(r) } else { r.text(8) });
    o.links.link_log = r.chance(30);
    let i = &mut o.instruments;
    i.trace = r.opt(30, p);
    i.lstrace = r.opt(20, p);
    if r.chance(30) {
        i.lstrace_from = r.u64_any();
    }
    if r.chance(30) {
        i.lstrace_steps = r.u64_any();
    }
    i.fold_at = r.opt(30, |r| if valid_late { Valid::fold_at(r) } else { r.text(8) });
    i.signatures = r.opt(30, p);
    for _ in 0..r.below(9) {
        let lo = r.next() as u32;
        let hi = lo.saturating_add(r.below(0x1000) as u32);
        i.probes.mmio_windows.push(MmioWindow { lo, hi });
    }
    if r.chance(30) {
        i.probes.log_max = r.u64_any();
    }
    if r.chance(30) {
        i.probes.uem_regs = if r.chance(20) { u32::MAX } else { r.next() as u32 };
    }
    i.probes.mmio_hist = r.chance(30);
    i.probes.coverage = r.chance(30);
    if r.chance(30) {
        i.probes.coverage_out = Some(r.path());
    }
    for _ in 0..r.below(65) {
        i.probes.watch.push(r.next() as u32 & !1);
    }
    if r.chance(30) {
        i.probes.watch_max = r.next() as u32;
    }
    i.probes.pc_hist = r.chance(30);
    if r.chance(30) {
        i.probes.watch_pc = r.next() as u32;
    }
    if r.chance(30) {
        i.probes.report_top = r.below(0x1_0000) as u32;
    }
    i.swi_log = r.chance(30);
    i.dsp_log = r.chance(30);
    if r.chance(30) {
        i.poll_k = r.range(1, u64::from(u32::MAX)) as u32;
    }
    if r.chance(30) {
        i.speed_every = r.u64_any();
    }
    o.scripts.keys = r.opt(30, |r| if valid_late { Valid::keys(r) } else { r.text(10) });
    o.scripts.scenario = r.opt(20, p);
    o.scripts.scenario_shots = r.opt(20, p);
    let sn = &mut o.snapshots;
    if r.chance(40) {
        sn.out = Some(r.path());
        for _ in 0..r.range(1, 16) {
            let event = r.opt(50, |r| SnapEvent::ALL[r.below(5) as usize]);
            sn.at.push(SnapshotPoint { event, at: r.u64_any() });
        }
    }
    sn.restore = r.opt(20, p);
    sn.rewind = r.opt(30, |r| Rewind {
        every: r.range(1, u64::MAX),
        slots: r.range(1, 64) as u32,
    });
    if r.chance(20) {
        sn.rewind_out = r.path();
    }
    let m = &mut o.machine;
    if r.chance(30) {
        m.watchdog = Watchdog::Permissive;
    }
    m.irq_deliver = r.chance(70);
    m.abort_at = r.opt(20, |r| AbortAt {
        step: r.range(1, u64::MAX),
        fetch: r.chance(50),
    });
    m.swi_nop = r.chance(20);
    m.nor_instant = r.chance(20);
    m.osmo = r.chance(70);
    m.bootrom_legacy = r.chance(20);
    m.power_hold = r.opt(30, |r| r.u64_any()).filter(|&h| h != u64::MAX);
    let out = &mut o.outputs;
    out.screenshot = r.opt(30, p);
    if r.chance(30) {
        out.shot_every = r.below(i64::MAX as u64 + 1);
    }
    if r.chance(30) {
        out.shot_scale = r.below(0x1_0000) as u32;
    }
    out.audio_out = r.opt(30, p);
    out.mute = r.chance(30);
    out.quiet = r.chance(30);
    if r.chance(60) {
        o.run.steps = r.below(i64::MAX as u64 + 1);
    }
    o.run.entry_only = r.chance(10);
    o
}

/// The renderer's arguments after the program's name.
fn run_args(o: &SessionOptions) -> Vec<String> {
    let mut out = vec![String::from("ngfxe run")];
    out.extend(render::to_run_args(o).expect("expressible by construction"));
    out
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(400))]

    /// render ∘ `ngfxe run`'s parse is the identity over what a command line can say.
    #[test]
    fn ngfxe_run_command_lines_round_trip(seed in any::<u64>()) {
        let mut o = options(&mut Rng::seeded(seed), true);
        if o.run.entry_only {
            o.run.entry_only = false; // `ngfxe identify`'s, not `ngfxe run`'s
        }
        let nat = run_args(&o);
        let via_native = native::parse_run(&nat).unwrap_or_else(|e| panic!("{nat:?}: {e}"));
        prop_assert_eq!(via_native, o);
    }

    /// A frontend's flags beside the session's change nothing of the options (`ngfxe`'s `--json`, `--replay`).
    #[test]
    fn a_frontends_flags_leave_the_options_alone(seed in any::<u64>()) {
        let mut o = options(&mut Rng::seeded(seed), true);
        o.run.entry_only = false;
        let mut nat = run_args(&o);
        let plain = native::parse_run(&nat).unwrap_or_else(|e| panic!("{nat:?}: {e}"));
        // before the rest: a native command line may end in `-- IMAGE`
        nat.insert(1, String::from("--replay=session.ngrl"));
        nat.insert(1, String::from("--json"));
        let (with, front, _) = native::parse_run_edge::<Front>(&nat).unwrap_or_else(|e| panic!("{nat:?}: {e}"));
        prop_assert_eq!(with, plain);
        prop_assert_eq!(front, Front { json: true, replay: Some(String::from("session.ngrl")) });
    }

    /// Any argument list is answered (a run or an exit), never a panic.
    #[test]
    fn any_command_line_is_answered(seed in any::<u64>()) {
        let mut r = Rng::seeded(seed);
        let n = r.below(8);
        let flags: Vec<String> = native::run_command()
            .get_arguments()
            .filter_map(|a| a.get_long().map(|l| format!("--{l}")))
            .collect();
        let mut args = Vec::new();
        for _ in 0..n {
            if r.chance(60) {
                args.push(flags[r.below(flags.len() as u64) as usize].clone());
            } else {
                args.push(r.text(10));
            }
        }
        let mut nat = vec![String::from("ngfxe run")];
        nat.extend(args);
        let _ = native::parse_run(&nat);
    }
}

#[test]
fn what_no_command_line_says_is_inexpressible() {
    let o = SessionOptions {
        keep: Some(ngfxe_emu_proto::options::PhoneFolderRef {
            folder: String::from("f"),
        }),
        ..SessionOptions::default()
    };
    assert!(render::to_run_args(&o).is_err());
    let mut o = SessionOptions::default();
    o.run.interactive = true;
    assert!(render::to_run_args(&o).is_err());
    let mut o = SessionOptions::default();
    o.net.cell.name = String::from("a,b");
    assert!(render::to_run_args(&o).is_err());
    let mut o = SessionOptions::default();
    o.snapshots.at.push(SnapshotPoint { event: None, at: 1 });
    assert!(render::to_run_args(&o).is_err(), "points without --snapshot-out");
    let mut o = SessionOptions::default();
    o.machine.bootrom_discovery = Some(ngfxe_emu_proto::options::BootromDiscovery::default());
    assert!(
        render::to_run_args(&o).is_err(),
        "the boot ROM's discovery flags are removed"
    );
    let mut o = SessionOptions::default();
    o.machine.dsp = ngfxe_emu_proto::options::DspChoice::Null;
    assert!(render::to_run_args(&o).is_err(), "the round trip renders the HLE alone");
}

/// `ngfxe run --dsp`: each mode as the command line spells it, the HLE by default; a mode it does not know, or a replay
/// without its file, is refused naming the option.
#[test]
fn ngfxe_run_takes_dsp() {
    use ngfxe_emu_proto::options::DspChoice;
    let run = |extra: &[&str]| {
        let mut args = vec![String::from("ngfxe run")];
        args.extend(extra.iter().map(|s| String::from(*s)));
        args.push(String::from("img.bin"));
        native::parse_run(&args)
    };
    assert_eq!(run(&[]).unwrap().machine.dsp, DspChoice::Hle);
    for (spelt, want) in [
        ("hle", DspChoice::Hle),
        ("null", DspChoice::Null),
        ("lle", DspChoice::Lle),
        ("shadow", DspChoice::Shadow),
        ("replay:t.mdit", DspChoice::Replay(HostPath(String::from("t.mdit")))),
    ] {
        assert_eq!(run(&["--dsp", spelt]).unwrap().machine.dsp, want, "{spelt}");
        assert_eq!(DspChoice::parse(spelt).map(|d| d.name()), Some(want.name()));
    }
    for bad in ["", "HLE", "replay", "replay:", "lle2"] {
        let e = run(&["--dsp", bad]).expect_err(bad).to_string();
        assert!(e.contains("--dsp"), "{bad}: {e}");
    }
}
