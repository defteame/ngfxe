// SPDX-License-Identifier: MPL-2.0

//! The scenario engine against values recorded on the reference implementation's engine in a measuring harness: every
//! line, key, verdict, reason and `scenario` section, not only the verdict. The parse table is from the same harness:
//! each script's refusal, or its parsed commands and identity (`script_fnv`).

mod support;

use ngfxe_digest::fold::screen_hash;
use ngfxe_emu_core::{Diag, ResultCode, Stream};
use ngfxe_emu_script::scenario::{STATE_VERSION, Scenario, ScenarioIo, ScnCmd, ScnStatus};
use ngfxe_emu_state::{load, save};

use support::lines;

const COLS: u16 = 8;
const ROWS: u16 = 4;

/// The fake: a screen, a keypad that knows every key but `nokey`, a power state, and screenshot requests.
#[derive(Clone, Default)]
struct Fake {
    frame: Vec<u8>,
    fb_gen: u64,
    keys: Vec<String>,
    key_at: Vec<u64>,
    now: u64,
    on: Option<bool>,
    shots: Vec<String>,
    /// Every line in order: the keypad's `KEY name:d now=N`, `SHOT path`, and the engine's lines.
    log: Vec<String>,
}

impl Fake {
    fn new() -> Fake {
        Fake {
            frame: vec![0; usize::from(COLS) * usize::from(ROWS) * 3],
            ..Fake::default()
        }
    }

    /// Paints pixel (x, y) and bumps the generation, as the LCD does.
    fn paint(&mut self, x: u16, y: u16, v: u8) {
        let at = (usize::from(y) * usize::from(COLS) + usize::from(x)) * 3;
        self.frame[at..at + 3].fill(v);
        self.fb_gen += 1;
    }
}

impl ScenarioIo for Fake {
    fn render(&mut self, rgb: &mut [u8]) {
        rgb.copy_from_slice(&self.frame);
    }
    fn key(&mut self, name: &str, down: bool, out: &mut Vec<Diag>) -> bool {
        let k = format!("{name}:{}", if down { "d" } else { "u" });
        out.push(stdout(format!("KEY {k} now={}", self.now)));
        if self.keys.len() < 16 {
            self.keys.push(k);
            self.key_at.push(self.now);
        }
        true
    }
    fn key_known(&self, name: &str) -> bool {
        name != "nokey"
    }
    fn shot(&mut self, path: &str, out: &mut Vec<Diag>) {
        out.push(stdout(format!("SHOT {path}")));
        self.shots.push(String::from(path));
    }
    fn powered(&self) -> Option<bool> {
        self.on
    }
    fn sensor(&mut self, id: u16, value: i32, out: &mut Vec<Diag>) -> bool {
        out.push(stdout(format!("SENSOR {id}={value} now={}", self.now)));
        id != 7
    }
}

fn stdout(text: String) -> Diag {
    Diag::Line {
        stream: Stream::Stdout,
        text,
    }
}

fn parse(text: &str, f: &Fake) -> Result<Scenario, String> {
    Scenario::parse(text.as_bytes(), COLS, ROWS, f, "")
}

/// One poll, its lines appended to the fake's log.
fn poll(s: &mut Scenario, f: &mut Fake, t: u64) -> ScnStatus {
    let mut out = Vec::new();
    let fb_gen = f.fb_gen;
    let st = s.poll(f, t, fb_gen, &mut out);
    f.log.extend(lines(&out).into_iter().map(String::from));
    st
}

fn finish(s: &mut Scenario, f: &mut Fake, t: u64, off: bool) -> ScnStatus {
    let mut out = Vec::new();
    let st = s.finish(t, off, &mut out);
    f.log.extend(lines(&out).into_iter().map(String::from));
    st
}

/// A run: poll-sized (1M) steps from `from` to `to`.
fn run(s: &mut Scenario, f: &mut Fake, from: u64, to: u64) -> ScnStatus {
    let mut st = ScnStatus::Running;
    let mut t = from;
    while t <= to && st == ScnStatus::Running {
        f.now = t;
        st = poll(s, f, t);
        t += 1_000_000;
    }
    st
}

fn take_log(f: &mut Fake) -> Vec<String> {
    core::mem::take(&mut f.log)
}

/// The measuring harness's parse dump of one command.
fn dump(c: &ScnCmd) -> String {
    let mut s = format!(
        "op={} name={} r={},{},{},{} s={},{},{},{} ne={}",
        c.op as u8,
        c.name,
        c.region[0],
        c.region[1],
        c.region[2],
        c.region[3],
        c.still[0],
        c.still[1],
        c.still[2],
        c.still[3],
        c.expect.len()
    );
    for e in &c.expect {
        s.push_str(&format!(" e={e:016X}"));
    }
    s.push_str(&format!(
        " settle={} timeout={} hold={} gap={} steps={} new={} occ={} line={}",
        c.settle,
        c.timeout,
        c.hold,
        c.gap,
        c.steps,
        u8::from(c.is_new),
        c.occ,
        c.line
    ));
    s
}

fn unhex(s: &str) -> Vec<u8> {
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap())
        .collect()
}

#[test]
fn every_parse_is_the_recorded_one() {
    let f = Fake::new();
    for (text, want) in PARSES {
        match (parse(text, &f), want) {
            (Err(e), Err(w)) => assert_eq!(e, *w, "{text:?}"),
            (Ok(s), Ok((fnv, cmds))) => {
                assert_eq!(s.script_fnv(), *fnv, "{text:?}: the script's identity");
                let got: Vec<String> = s.commands().iter().map(dump).collect();
                assert_eq!(got, *cmds, "{text:?}");
            }
            (got, want) => panic!("{text:?}: {got:?}, recorded: {want:?}"),
        }
    }
    // the long lines, built as the harness built them
    assert_eq!(
        parse(&format!("{}\n", "x".repeat(512)), &f).unwrap_err(),
        "scenario line 1: line too long"
    );
    let e = parse(&format!("{}\n", "x".repeat(511)), &f).unwrap_err();
    assert_eq!(e.len(), 299, "cut to the frontend's 300-byte buffer");
    assert_eq!(e, format!("scenario line 1: unknown command: {}", "x".repeat(265)));
    // 28 tokens: only the first 24 are read
    let mut t = String::from("screen x");
    for k in 1..=25 {
        t.push_str(&format!(" settle={k}"));
    }
    t.push_str(" frob\n");
    assert_eq!(parse(&t, &f).unwrap().commands()[0].settle, 22);
    // a view of no size
    assert!(Scenario::parse(b"end\n", 0, ROWS, &f, "").is_err());
    // the script ends at a NUL, as a C string does
    assert_eq!(parse("end\n\0frob\n", &f).unwrap().commands().len(), 1);
    // a file over 64 KiB
    let big = vec![b'\n'; 65_536];
    assert_eq!(
        Scenario::load("s.scn", &big, COLS, ROWS, &f, "").unwrap_err(),
        "s.scn: longer than 64 KiB"
    );
    assert!(
        Scenario::load("s.scn", &big[..65_535], COLS, ROWS, &f, "").is_err(),
        "no commands, but read"
    );
}

#[test]
fn parsed_options_and_name_uses() {
    let f = Fake::new();
    let s = parse(
        "screen idle region=0,2,8,2 still=0,1,8,3 settle=4M timeout=50M expect=0x1,ABCD\n\
         key lsk hold=3M\nwait 5M\nmark x region=0,0,2,2\noff timeout=9G\nend\n",
        &f,
    )
    .unwrap();
    let c = s.commands();
    assert_eq!(c.len(), 6);
    assert_eq!(c[0].expect, [1, 0xABCD]);
    assert_eq!(c[0].settle, 4_000_000);
    assert_eq!((c[0].still[1], c[0].still[3]), (1, 3));
    assert_eq!(c[1].hold, 3_000_000);
    assert_eq!(c[4].timeout, 9_000_000_000);
    let s = parse("screen a\nmark a\nscreen b\nscreen a\nscreen a\n", &f).unwrap();
    let occ: Vec<u16> = s.commands().iter().map(|c| c.occ).collect();
    assert_eq!(occ, [1, 1, 1, 2, 3], "a name's n-th use, per op");
}

#[test]
fn settle_key_and_end() {
    let mut f = Fake::new();
    let mut s = parse("screen boot settle=10M\nkey lsk\nscreen menu settle=10M\nend\n", &f).unwrap();
    let mut st = ScnStatus::Running;
    let mut t = 0u64;
    while t <= 60_000_000 && st == ScnStatus::Running {
        f.now = t;
        if t <= 20_000_000 {
            f.paint((t / 1_000_000 % u64::from(COLS)) as u16, 0, t as u8);
        }
        if f.keys.len() == 1 && t == f.key_at[0] + 2_000_000 {
            f.paint(1, 3, 0x77);
        }
        st = poll(&mut s, &mut f, t);
        assert!(
            !(s.pc == 1 && f.keys.is_empty()),
            "the key goes down in the poll that passes the checkpoint"
        );
        t += 1_000_000;
    }
    assert_eq!(st, ScnStatus::Pass);
    assert_eq!(f.keys, ["lsk:d", "lsk:u"]);
    assert_eq!(f.key_at[1] - f.key_at[0], 3_000_000);
    assert_eq!(s.n_checkpoints, 2);
    // the frame's last change is at 7M ((u8)(k·1M) repeats every 4 columns' worth), so it rests at 17M
    assert_eq!(
        take_log(&mut f),
        [
            "SCN ok     boot step=17000000 hash=F836B323393AF025 region=0,0,8,4 waited=17000000",
            "KEY lsk:d now=17000000",
            "SCN key    lsk step=17000000 down",
            "KEY lsk:u now=20000000",
            "SCN key    lsk step=20000000 up",
            "SCN ok     menu step=33000000 hash=C8FB736803DFF9B6 region=0,0,8,4 waited=10000000",
            "SCN result PASS step=33000000 checkpoints=2",
        ]
    );
    assert_eq!(s.why(), "");

    // typing: press, hold, release, gap -- no two edges closer than 3M
    let mut f = Fake::new();
    let mut s = parse("key 1\nkey 1\nkey 2 hold=3M gap=0\nkey 3\nend\n", &f).unwrap();
    assert_eq!(run(&mut s, &mut f, 0, 100_000_000), ScnStatus::Pass);
    assert_eq!(f.keys.len(), 8);
    assert_eq!(f.key_at[2] - f.key_at[1], 3_000_000, "1 up .. 1 down");
    assert_eq!(f.key_at[5] - f.key_at[4], 3_000_000, "2 held 3M");
    assert_eq!(f.key_at[6] - f.key_at[5], 0, "gap=0");
    assert_eq!(f.keys[7], "3:u");
    assert_eq!(s.n_checkpoints, 0);
    assert_eq!(
        take_log(&mut f),
        [
            "KEY 1:d now=0",
            "SCN key    1 step=0 down",
            "KEY 1:u now=3000000",
            "SCN key    1 step=3000000 up",
            "KEY 1:d now=6000000",
            "SCN key    1 step=6000000 down",
            "KEY 1:u now=9000000",
            "SCN key    1 step=9000000 up",
            "KEY 2:d now=12000000",
            "SCN key    2 step=12000000 down",
            "KEY 2:u now=15000000",
            "SCN key    2 step=15000000 up",
            "KEY 3:d now=15000000",
            "SCN key    3 step=15000000 down",
            "KEY 3:u now=18000000",
            "SCN key    3 step=18000000 up",
            "SCN result PASS step=21000000 checkpoints=0",
        ]
    );

    // the star and hash keys are spelled out (`#` is the comment)
    let f = Fake::new();
    let s = parse("key star\nkey hash # a comment\nend\n", &f).unwrap();
    assert_eq!(
        (s.commands()[0].name.as_str(), s.commands()[1].name.as_str()),
        ("*", "#")
    );

    // press / release: a key left down through a checkpoint (a charger)
    let mut f = Fake::new();
    let mut s = parse(
        "press charger\nscreen plugged settle=2M\nrelease charger gap=0\nend\n",
        &f,
    )
    .unwrap();
    assert_eq!(run(&mut s, &mut f, 0, 50_000_000), ScnStatus::Pass);
    assert_eq!(f.keys, ["charger:d", "charger:u"]);
    assert_eq!(s.n_checkpoints, 1, "checked while down");
    assert!(f.key_at[1] - f.key_at[0] >= 5_000_000, "gap + settle while down");
    assert_eq!(
        take_log(&mut f),
        [
            "KEY charger:d now=0",
            "SCN key    charger step=0 down",
            "SCN ok     plugged step=5000000 hash=0243CFA845185AA5 region=0,0,8,4 waited=2000000",
            "KEY charger:u now=5000000",
            "SCN key    charger step=5000000 up",
            "SCN result PASS step=5000000 checkpoints=1",
        ]
    );
    assert!(parse("press lsk hold=3M\n", &f).is_err(), "a press has no hold");
}

/// A checkpoint that names two pictures takes either, and no third.
#[test]
fn two_expected_pictures() {
    let view = |v: u8| {
        let mut f = Fake::new();
        f.paint(0, 2, v);
        let h = screen_hash(&f.frame, COLS, 0, 2, 8, 2).unwrap();
        (f, h)
    };
    let script = format!(
        "screen z region=0,2,8,2 settle=2M timeout=20M expect={:X},{:X}\nend\n",
        view(1).1,
        view(2).1
    );
    for (v, met) in [(1, ScnStatus::Pass), (2, ScnStatus::Pass), (3, ScnStatus::Fail)] {
        let (mut f, h) = view(v);
        let mut s = parse(&script, &f).unwrap();
        assert_eq!(run(&mut s, &mut f, 0, 40_000_000), met, "picture {v}");
        let log = take_log(&mut f);
        assert!(log[0].contains(&format!("hash={h:016X}")), "{log:?}");
    }
}

#[test]
fn expect_and_timeout() {
    let mut f = Fake::new();
    let zero = screen_hash(&f.frame, COLS, 0, 2, 8, 2).unwrap();
    assert_eq!(
        zero, 0xA09D_945A_1CD8_D6E5,
        "the recorded hash of an all-zero 8x4 frame's bottom half"
    );
    let mut s = parse(&format!("screen z region=0,2,8,2 settle=2M expect={zero:X}\nend\n"), &f).unwrap();
    f.paint(0, 0, 9);
    assert_eq!(run(&mut s, &mut f, 0, 10_000_000), ScnStatus::Pass);
    assert_eq!(
        take_log(&mut f),
        [
            "SCN ok     z step=2000000 hash=A09D945A1CD8D6E5 region=0,2,8,2 waited=2000000",
            "SCN result PASS step=2000000 checkpoints=1",
        ]
    );

    // a pixel outside the region that never rests: rest is judged on the whole view by default ...
    let mut s = parse(
        &format!("screen z region=0,2,8,2 settle=2M timeout=20M expect={zero:X}\nend\n"),
        &f,
    )
    .unwrap();
    let (mut st, mut t) = (ScnStatus::Running, 0u64);
    while t <= 40_000_000 && st == ScnStatus::Running {
        f.paint(3, 0, (t / 1_000_000) as u8);
        st = poll(&mut s, &mut f, t);
        t += 1_000_000;
    }
    assert_eq!(st, ScnStatus::Fail);
    assert_eq!(
        take_log(&mut f),
        [
            "SCN FAIL   z step=20000000 hash=A09D945A1CD8D6E5 region=0,2,8,2 timeout: the screen never settled on an \
             expected hash",
            "SCN result FAIL step=20000000 checkpoints=0  checkpoint z timed out",
        ]
    );
    assert_eq!(s.why(), "checkpoint z timed out");
    // ... unless `still` names where rest is judged
    let mut s = parse(
        &format!("screen z region=0,2,8,2 still=0,1,8,3 settle=2M timeout=20M expect={zero:X}\nend\n"),
        &f,
    )
    .unwrap();
    let (mut st, mut t) = (ScnStatus::Running, 0u64);
    while t <= 40_000_000 && st == ScnStatus::Running {
        f.paint(3, 0, (t / 1_000_000) as u8);
        st = poll(&mut s, &mut f, t);
        t += 1_000_000;
    }
    assert_eq!(st, ScnStatus::Pass);
    assert_eq!(
        take_log(&mut f),
        [
            "SCN ok     z step=2000000 hash=A09D945A1CD8D6E5 region=0,2,8,2 waited=2000000",
            "SCN result PASS step=2000000 checkpoints=1",
        ]
    );

    // `new`: a splash at rest passes `screen splash`; `screen menu new` waits for a different view
    let mut f = Fake::new();
    let script = "screen splash settle=2M\nscreen menu new settle=2M timeout=30M\nend\n";
    let mut s = parse(script, &f).unwrap();
    let (mut st, mut passed_at, mut t) = (ScnStatus::Running, 0, 0u64);
    while t <= 60_000_000 && st == ScnStatus::Running {
        if t == 10_000_000 {
            f.paint(2, 2, 0x55);
        }
        st = poll(&mut s, &mut f, t);
        passed_at = t;
        t += 1_000_000;
    }
    assert_eq!(st, ScnStatus::Pass);
    assert_eq!(passed_at, 12_000_000, "the menu, not the splash");
    assert_eq!(s.n_checkpoints, 2);
    assert_eq!(
        take_log(&mut f),
        [
            "SCN ok     splash step=2000000 hash=0243CFA845185AA5 region=0,0,8,4 waited=2000000",
            "SCN ok     menu step=12000000 hash=1F8D1AF5BB052262 region=0,0,8,4 waited=10000000",
            "SCN result PASS step=12000000 checkpoints=2",
        ]
    );
    // ... and with no change at all it times out, golden or not
    let mut s = parse(script, &f).unwrap();
    assert_eq!(run(&mut s, &mut f, 0, 60_000_000), ScnStatus::Fail, "nothing changes");
    assert_eq!(
        take_log(&mut f),
        [
            "SCN ok     splash step=2000000 hash=1F8D1AF5BB052262 region=0,0,8,4 waited=2000000",
            "SCN FAIL   menu step=32000000 hash=1F8D1AF5BB052262 region=0,0,8,4 timeout: the screen never settled on \
             a new view",
            "SCN result FAIL step=32000000 checkpoints=1  checkpoint menu timed out",
        ]
    );
    assert!(parse("key lsk new\n", &f).is_err());

    // `new` is about the region: an icon outside it (row 0) is not the screen; the change inside is
    let mut f = Fake::new();
    let mut s = parse(
        "screen idle settle=2M\nscreen ringing region=0,1,8,3 settle=2M timeout=60M new\nend\n",
        &f,
    )
    .unwrap();
    let (mut st, mut passed_at, mut t) = (ScnStatus::Running, 0, 0u64);
    while t <= 80_000_000 && st == ScnStatus::Running {
        if t == 10_000_000 {
            f.paint(0, 0, 0x33);
        }
        if t == 30_000_000 {
            f.paint(2, 2, 0x44);
        }
        st = poll(&mut s, &mut f, t);
        passed_at = t;
        t += 1_000_000;
    }
    assert_eq!(st, ScnStatus::Pass);
    assert_eq!(passed_at, 32_000_000, "the region's own change, not the icon");
    assert_eq!(
        take_log(&mut f),
        [
            "SCN ok     idle step=2000000 hash=0243CFA845185AA5 region=0,0,8,4 waited=2000000",
            "SCN ok     ringing step=32000000 hash=237D7B72E4312629 region=0,1,8,3 waited=30000000",
            "SCN result PASS step=32000000 checkpoints=2",
        ]
    );

    // the reverse trap: a still region while the rest of the view animates is not rest
    let mut s = parse("screen boot region=0,3,8,1 settle=2M timeout=20M\nend\n", &f).unwrap();
    let (mut st, mut t) = (ScnStatus::Running, 0u64);
    while t <= 40_000_000 && st == ScnStatus::Running {
        if t < 30_000_000 {
            f.paint(5, 1, (t / 1_000_000) as u8);
        }
        st = poll(&mut s, &mut f, t);
        t += 1_000_000;
    }
    assert_eq!(st, ScnStatus::Fail, "animating until 30M > timeout 20M");
    assert_eq!(
        take_log(&mut f),
        [
            "SCN FAIL   boot step=20000000 hash=81D23FD7003C2305 region=0,3,8,1 timeout: the screen never settled",
            "SCN result FAIL step=20000000 checkpoints=0  checkpoint boot timed out",
        ]
    );

    let mut s = parse("screen never settle=2M timeout=20M expect=1234\nend\n", &f).unwrap();
    assert_eq!(run(&mut s, &mut f, 0, 100_000_000), ScnStatus::Fail);
    assert_eq!(s.why(), "checkpoint never timed out");
    assert_eq!(
        take_log(&mut f),
        [
            "SCN FAIL   never step=20000000 hash=BC2D4124C7D93BB8 region=0,0,8,4 timeout: the screen never settled on \
             an expected hash",
            "SCN result FAIL step=20000000 checkpoints=0  checkpoint never timed out",
        ]
    );
}

#[test]
fn off_and_early_end() {
    let mut f = Fake::new();
    let script = "key power hold=26M\noff timeout=2G\nend\n";
    let mut s = parse(script, &f).unwrap();
    assert_eq!(run(&mut s, &mut f, 0, 40_000_000), ScnStatus::Running);
    assert_eq!(finish(&mut s, &mut f, 40_000_000, true), ScnStatus::Pass);
    assert_eq!(
        take_log(&mut f),
        [
            "KEY power:d now=0",
            "SCN key    power step=0 down",
            "KEY power:u now=26000000",
            "SCN key    power step=26000000 up",
            "SCN ok     off step=40000000",
            "SCN result PASS step=40000000 checkpoints=1",
        ]
    );

    // the same script, but the run ends for another reason: a failure
    let mut s = parse(script, &f).unwrap();
    let _ = run(&mut s, &mut f, 0, 40_000_000);
    assert_eq!(finish(&mut s, &mut f, 40_000_000, false), ScnStatus::Fail);
    assert_eq!(s.why(), "the run ended at line 2 before the script did");
    assert_eq!(
        take_log(&mut f)[4..],
        ["SCN result FAIL step=40000000 checkpoints=0  the run ended at line 2 before the script did"]
    );

    // the long press: off while the key is still held meets the `off`
    let mut s = parse("key power hold=40M\noff\n", &f).unwrap();
    let _ = run(&mut s, &mut f, 0, 30_000_000);
    assert_eq!(finish(&mut s, &mut f, 30_000_000, true), ScnStatus::Pass);
    assert_eq!(
        take_log(&mut f),
        [
            "KEY power:d now=0",
            "SCN key    power step=0 down",
            "SCN ok     off step=30000000",
            "SCN result PASS step=30000000 checkpoints=1",
        ]
    );
    // ... but not a key with something else after it
    let mut s = parse("key power hold=40M\nscreen x\noff\n", &f).unwrap();
    let _ = run(&mut s, &mut f, 0, 30_000_000);
    assert_eq!(finish(&mut s, &mut f, 30_000_000, true), ScnStatus::Fail);
    assert_eq!(
        take_log(&mut f)[2..],
        ["SCN result FAIL step=30000000 checkpoints=0  the phone switched itself off at line 1"]
    );

    // a runner that says whether the phone is on: `off` passes while the run goes on, and the script continues
    let mut f = Fake::new();
    let mut s = parse(
        "key power hold=26M\noff\nkey power\nscreen booted settle=2M timeout=40M new\nend\n",
        &f,
    )
    .unwrap();
    f.on = Some(true);
    let (mut st, mut t) = (ScnStatus::Running, 0u64);
    while t <= 200_000_000 && st == ScnStatus::Running {
        f.now = t;
        if t == 30_000_000 {
            f.on = Some(false); // the long press
        }
        if f.on == Some(false) && f.keys.len() == 3 {
            f.on = Some(true);
            f.paint(4, 2, 0x99);
        }
        st = poll(&mut s, &mut f, t);
        t += 1_000_000;
    }
    assert_eq!(st, ScnStatus::Pass);
    assert_eq!(s.n_checkpoints, 2, "off, booted");
    assert_eq!(f.keys[2], "power:d");
    assert_eq!(
        take_log(&mut f),
        [
            "KEY power:d now=0",
            "SCN key    power step=0 down",
            "KEY power:u now=26000000",
            "SCN key    power step=26000000 up",
            "SCN ok     off step=30000000",
            "KEY power:d now=30000000",
            "SCN key    power step=30000000 down",
            "KEY power:u now=33000000",
            "SCN key    power step=33000000 up",
            "SCN ok     booted step=38000000 hash=324B62C963E703EE region=0,0,8,4 waited=2000000",
            "SCN result PASS step=38000000 checkpoints=2",
        ]
    );

    // switching off when nobody asked is a failure too (a runner that cannot say)
    f.on = None;
    let mut s = parse("screen a settle=500M\nend\n", &f).unwrap();
    let _ = run(&mut s, &mut f, 0, 10_000_000);
    assert_eq!(finish(&mut s, &mut f, 10_000_000, true), ScnStatus::Fail);
    assert_eq!(s.why(), "the phone switched itself off at line 1");
    assert_eq!(
        take_log(&mut f),
        ["SCN result FAIL step=10000000 checkpoints=0  the phone switched itself off at line 1"]
    );

    // what may follow a power-off: nothing, or `end`
    let mut s = parse("off\nkey 1\nend\n", &f).unwrap();
    let _ = run(&mut s, &mut f, 0, 3_000_000);
    assert_eq!(finish(&mut s, &mut f, 3_000_000, true), ScnStatus::Fail);
    assert_eq!(
        take_log(&mut f),
        [
            "SCN ok     off step=3000000",
            "SCN result FAIL step=3000000 checkpoints=1  commands after `off` cannot run: the phone is off",
        ]
    );
    let mut s = parse("wait 1\n", &f).unwrap();
    assert_eq!(finish(&mut s, &mut f, 0, false), ScnStatus::Fail);
    assert_eq!(
        take_log(&mut f),
        ["SCN result FAIL step=0 checkpoints=0  the run ended at line 1 before the script did"]
    );
    let mut s = parse("off timeout=5M\nend\n", &f).unwrap();
    assert_eq!(run(&mut s, &mut f, 0, 10_000_000), ScnStatus::Fail);
    assert_eq!(
        take_log(&mut f),
        ["SCN result FAIL step=5000000 checkpoints=0  expected the phone to switch off"]
    );
    assert_eq!(
        finish(&mut s, &mut f, 10_000_000, true),
        ScnStatus::Fail,
        "a verdict stays"
    );
    assert!(take_log(&mut f).is_empty());
}

/// The sensor verb: a decimal or hex id and a signed value, given at once before the next command, both part of the
/// script's identity. Refused without both or with an option; the run fails where no part of the phone takes the id.
#[test]
fn a_sensor_setting_is_given_at_once() {
    let mut f = Fake::new();
    let mut s = parse(
        "sensor 256 900
sensor 0x102 -490
wait 2M
end
",
        &f,
    )
    .unwrap();
    assert_eq!(run(&mut s, &mut f, 0, 10_000_000), ScnStatus::Pass);
    assert_eq!(
        take_log(&mut f),
        [
            "SENSOR 256=900 now=0",
            "SCN sensor 256 900 step=0",
            "SENSOR 258=-490 now=0",
            "SCN sensor 258 -490 step=0",
            "SCN result PASS step=2000000 checkpoints=0",
        ]
    );
    let a = parse(
        "sensor 256 900
",
        &f,
    )
    .unwrap()
    .script_fnv();
    let b = parse(
        "sensor 256 901
",
        &f,
    )
    .unwrap()
    .script_fnv();
    let c = parse(
        "sensor 257 900
",
        &f,
    )
    .unwrap()
    .script_fnv();
    assert!(a != b && a != c && b != c);
    for bad in [
        "sensor 256
",
        "sensor
",
        "sensor x 1
",
        "sensor 256 1.5
",
        "sensor 256 1 gap=1M
",
    ] {
        assert!(parse(bad, &f).is_err(), "{bad}");
    }
    let mut s = parse(
        "sensor 7 1
end
",
        &f,
    )
    .unwrap();
    assert_eq!(run(&mut s, &mut f, 0, 2_000_000), ScnStatus::Fail);
    assert!(
        take_log(&mut f)
            .iter()
            .any(|l| l.contains("sensor 7: no part of the phone takes it"))
    );
}

#[test]
fn marks_and_shots() {
    let mut f = Fake::new();
    f.paint(4, 2, 0x99);
    let mut s = Scenario::parse(
        b"mark m region=1,1,2,2\nmark m\nscreen s settle=0\nscreen s settle=0 timeout=0 expect=1\n",
        COLS,
        ROWS,
        &f,
        "shots/dir",
    )
    .unwrap();
    assert_eq!(run(&mut s, &mut f, 0, 10_000_000), ScnStatus::Fail);
    assert_eq!(
        take_log(&mut f),
        [
            "SCN mark   m step=0 hash=5467B0DA1D106495 region=1,1,2,2",
            "SHOT shots/dir/m.png",
            "SCN mark   m step=0 hash=324B62C963E703EE region=0,0,8,4",
            "SHOT shots/dir/m~2.png",
            "SCN ok     s step=0 hash=324B62C963E703EE region=0,0,8,4 waited=0",
            "SHOT shots/dir/s.png",
            "SCN FAIL   s step=0 hash=324B62C963E703EE region=0,0,8,4 timeout: the screen never settled on an expected \
             hash",
            "SHOT shots/dir/s~2.FAIL.png",
            "SCN result FAIL step=0 checkpoints=1  checkpoint s timed out",
        ]
    );
    assert_eq!(
        save("scenario", &mut s).unwrap(),
        unhex(MARKS_STATE),
        "the recorded section, byte for byte"
    );
    assert_eq!(STATE_VERSION, 1);
}

/// State: a scenario saved with its key down and loaded into a twin parsed from the same script goes on as the original
/// did (the release at the same step, `new` compared with the same view, the same verdict); another script refuses the
/// state. The sections equal the recorded ones byte for byte.
#[test]
fn state_roundtrip() {
    let script = "screen boot settle=10M\nkey lsk\nscreen menu settle=10M new\nend\n";
    let mut f = Fake::new();
    let mut a = parse(script, &f).unwrap();
    let mut t = 0u64;
    while t <= 60_000_000 && f.keys.is_empty() {
        f.now = t;
        if t <= 20_000_000 {
            f.paint((t / 1_000_000 % u64::from(COLS)) as u16, 0, t as u8);
        }
        assert_eq!(poll(&mut a, &mut f, t), ScnStatus::Running);
        t += 1_000_000;
    }
    assert_eq!((t, a.pc), (18_000_000, 1));
    assert_eq!(f.keys, ["lsk:d"], "down, not yet up");
    let bytes = save("scenario", &mut a).unwrap();
    assert_eq!(bytes, unhex(KEY_DOWN_STATE), "the recorded section, byte for byte");

    let mut g = f.clone();
    let mut b = parse(script, &g).unwrap();
    load("scenario", &mut b, &bytes).unwrap();
    assert_eq!(b.pc, a.pc);
    assert_eq!(save("scenario", &mut b).unwrap(), bytes, "saved again byte for byte");

    let mut sa = ScnStatus::Running;
    while t <= 80_000_000 && sa == ScnStatus::Running {
        f.now = t;
        g.now = t;
        if t == f.key_at[0] + 2_000_000 {
            f.paint(1, 3, 0x77);
            g.paint(1, 3, 0x77);
        }
        sa = poll(&mut a, &mut f, t);
        let sb = poll(&mut b, &mut g, t);
        assert_eq!(sb, sa);
        t += 1_000_000;
    }
    assert_eq!(sa, ScnStatus::Pass);
    assert_eq!(g.keys.len(), f.keys.len());
    assert_eq!(g.key_at[1], f.key_at[1], "the release, the same step");
    assert_eq!(b.n_checkpoints, a.n_checkpoints);
    assert_eq!(
        save("scenario", &mut a).unwrap(),
        unhex(ENDED_STATE),
        "the recorded section at the end"
    );
    assert_eq!(save("scenario", &mut b).unwrap(), unhex(ENDED_STATE));
    assert_eq!(
        g.log[g.log.len() - 5..],
        f.log[f.log.len() - 5..],
        "the twin's lines are the original's"
    );

    // Another script: the saved state is refused.
    let mut c = parse("screen boot settle=10M\nend\n", &g).unwrap();
    let e = load("scenario", &mut c, &bytes).unwrap_err();
    assert_eq!(e.code, ResultCode::ErrMismatch);
    assert!(e.why.contains("script"), "{}", e.why);
    // A command past the script's end is refused, never trusted.
    let mut bad = bytes.clone();
    bad[12..16].copy_from_slice(&9u32.to_le_bytes());
    let mut d = parse(script, &g).unwrap();
    let e = load("scenario", &mut d, &bad).unwrap_err();
    assert_eq!(
        (e.code, e.why.as_str()),
        (ResultCode::ErrFormat, "the scenario is at command 9 of 4")
    );
}

#[test]
fn the_restore_line() {
    let f = Fake::new();
    let s = parse("screen a\nend\n", &f).unwrap();
    assert_eq!(
        s.restored_line().unwrap(),
        "restored  the scenario starts at command 1 of 2 (line 1)"
    );
}

/// A script and its recorded parse: the refusal, or the script's identity and the commands.
type Parse = (&'static str, Result<(u64, &'static [&'static str]), &'static str>);

/// The recorded `scenario` section of `marks_and_shots`' script after its run (the harness's bytes).
const MARKS_STATE: &str = "E13E0D482C5773BE600000000300000002000000636865636B706F696E7420732074696D6564206F75740000000000000000\
0000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000\
0000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000\
0000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000\
0000000000000000000000000000000000000000010000000100000000000000000000000000000000000000000000000000\
0000000000000000EE03E763C9624B3200000000000000000101000000000000000000000000000000000000000000000000\
0000000000000000000000000000000000000000000000000000000000000000000000009999990000000000000000000000\
00000000000000000000000000000000000000000000";
/// The recorded `scenario` section of `state_roundtrip`'s script with its key down (step 18M).
const KEY_DOWN_STATE: &str = "3F67F6166FC80B1B600000000100000000000000000000000000000000000000000000000000000000000000000000000000\
0000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000\
0000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000\
0000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000\
000000000000000000000000000000000000000001000000014066030100000000002D310100000000000000000000000000\
406603010000000025F03A3923B336F8C0CF6A00000000000001000000404040808080C0C0C0000000404040808080C0C0C0\
0000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000\
00000000000000000000000000000000000000000000";
/// The recorded `scenario` section of `state_roundtrip`'s script after its end.
const ENDED_STATE: &str = "3F67F6166FC80B1B600000000300000001000000000000000000000000000000000000000000000000000000000000000000\
0000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000\
0000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000\
0000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000\
00000000000000000000000000000000000000000200000001408AF70100000000000000000000000000C0F35E0100000000\
002D310100000000B6F9DF036873FBC8C0F35E01000000000001000000404040808080C0C0C0000000404040808080C0C0C0\
0000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000\
00777777000000000000000000000000000000000000";

/// The recorded parse of each script.
const PARSES: &[Parse] = &[
    ("frobnicate\n", Err("scenario line 1: unknown command: frobnicate")),
    ("key nokey\n", Err("scenario line 1: the board has no key: nokey")),
    ("screen idle frob=1\n", Err("scenario line 1: bad option: frob=1")),
    (
        "screen idle hold=6M\n",
        Err("scenario line 1: option does not apply: hold=6M"),
    ),
    (
        "key lsk settle=1M\n",
        Err("scenario line 1: option does not apply: settle=1M"),
    ),
    (
        "screen idle region=4,2,8,4\n",
        Err("scenario line 1: region outside the view"),
    ),
    (
        "screen idle region=0,0,0,4\n",
        Err("scenario line 1: bad option: region=0,0,0,4"),
    ),
    (
        "screen idle still=0,0,9,1\n",
        Err("scenario line 1: still outside the view"),
    ),
    (
        "mark x still=0,0,2,2\n",
        Err("scenario line 1: option does not apply: still=0,0,2,2"),
    ),
    ("screen idle expect=zz\n", Err("scenario line 1: bad option: expect=zz")),
    ("wait\n", Err("scenario line 1: wait wants a step count")),
    ("screen\n", Err("scenario line 1: missing name after: screen")),
    (
        "screen bad/name\n",
        Err("scenario line 1: a name is letters, digits, - _ .: bad/name"),
    ),
    ("# only a comment\n", Err("scenario line 1: no commands")),
    (
        "press lsk hold=3M\n",
        Err("scenario line 1: option does not apply: hold=3M"),
    ),
    ("key lsk new\n", Err("scenario line 1: option does not apply: new")),
    (
        "\n\nwait 1\nwait x\n",
        Err("scenario line 4: wait wants a step count: x"),
    ),
    ("screen a=b\n", Err("scenario line 1: missing name after: screen")),
    ("screen idle foo\n", Err("scenario line 1: expected key=value: foo")),
    ("", Err("scenario line 0: no commands")),
    (
        "screen aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\n",
        Ok((
            0x5824B3D8B4C00123,
            &[
                "op=1 name=aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa r=0,0,0,0 s=0,0,0,0 ne=0 settle=26000000 timeout=600000000 hold=3000000 gap=3000000 steps=0 new=0 occ=1 line=1",
            ],
        )),
    ),
    (
        "screen aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\n",
        Err("scenario line 1: name too long: aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"),
    ),
    ("key lsk hold=0\n", Err("scenario line 1: bad option: hold=0")),
    ("key lsk hold=-1\n", Err("scenario line 1: bad option: hold=-1")),
    (
        "screen x expect=1,2,3,4,5,6,7,8,9\n",
        Err("scenario line 1: bad option: expect=1,2,3,4,5,6,7,8,9"),
    ),
    (
        "screen x expect=1,\n",
        Ok((
            0x9F26EE3D469E8F3A,
            &[
                "op=1 name=x r=0,0,0,0 s=0,0,0,0 ne=1 e=0000000000000001 settle=26000000 timeout=600000000 hold=3000000 gap=3000000 steps=0 new=0 occ=1 line=1",
            ],
        )),
    ),
    ("screen x expect=,1\n", Err("scenario line 1: bad option: expect=,1")),
    ("screen x expect=\n", Err("scenario line 1: bad option: expect=")),
    (
        "screen x region=1,1,1\n",
        Err("scenario line 1: bad option: region=1,1,1"),
    ),
    (
        "screen x region=1,1,1,1,\n",
        Err("scenario line 1: bad option: region=1,1,1,1,"),
    ),
    (
        "screen x region=0x1,0,1,1\n",
        Ok((
            0xBAE8A78C7C7EE391,
            &[
                "op=1 name=x r=1,0,1,1 s=0,0,0,0 ne=0 settle=26000000 timeout=600000000 hold=3000000 gap=3000000 steps=0 new=0 occ=1 line=1",
            ],
        )),
    ),
    (
        "screen x region=010,0,1,1\n",
        Err("scenario line 1: region outside the view"),
    ),
    (
        "screen x region= 1,0,1,1\n",
        Err("scenario line 1: bad option: region="),
    ),
    (
        "screen x region=+1,0,1,1\n",
        Ok((
            0xBAE8A78C7C7EE391,
            &[
                "op=1 name=x r=1,0,1,1 s=0,0,0,0 ne=0 settle=26000000 timeout=600000000 hold=3000000 gap=3000000 steps=0 new=0 occ=1 line=1",
            ],
        )),
    ),
    (
        "screen x region=-1,0,1,1\n",
        Err("scenario line 1: bad option: region=-1,0,1,1"),
    ),
    (
        "screen x region=65536,0,1,1\n",
        Err("scenario line 1: bad option: region=65536,0,1,1"),
    ),
    (
        "wait 1.5\n",
        Ok((
            0xAC3AFACCA9408134,
            &[
                "op=3 name= r=0,0,0,0 s=0,0,0,0 ne=0 settle=26000000 timeout=600000000 hold=3000000 gap=3000000 steps=2 new=0 occ=1 line=1",
            ],
        )),
    ),
    (
        "wait 5k\n",
        Ok((
            0xA90145D12DDD98E9,
            &[
                "op=3 name= r=0,0,0,0 s=0,0,0,0 ne=0 settle=26000000 timeout=600000000 hold=3000000 gap=3000000 steps=5000 new=0 occ=1 line=1",
            ],
        )),
    ),
    ("wait 5Mx\n", Err("scenario line 1: wait wants a step count: 5Mx")),
    (
        "wait 1e3\n",
        Ok((
            0xDBF367E1BE8E8D39,
            &[
                "op=3 name= r=0,0,0,0 s=0,0,0,0 ne=0 settle=26000000 timeout=600000000 hold=3000000 gap=3000000 steps=1000 new=0 occ=1 line=1",
            ],
        )),
    ),
    (
        "wait 0x10\n",
        Ok((
            0x0E5911FA04153D5A,
            &[
                "op=3 name= r=0,0,0,0 s=0,0,0,0 ne=0 settle=26000000 timeout=600000000 hold=3000000 gap=3000000 steps=16 new=0 occ=1 line=1",
            ],
        )),
    ),
    (
        "wait 0x10M\n",
        Ok((
            0x5605C8F2567F4C0A,
            &[
                "op=3 name= r=0,0,0,0 s=0,0,0,0 ne=0 settle=26000000 timeout=600000000 hold=3000000 gap=3000000 steps=16000000 new=0 occ=1 line=1",
            ],
        )),
    ),
    (
        "wait 1e30\n",
        Ok((
            0x72A1EAA19108692A,
            &[
                "op=3 name= r=0,0,0,0 s=0,0,0,0 ne=0 settle=26000000 timeout=600000000 hold=3000000 gap=3000000 steps=9223372036854775808 new=0 occ=1 line=1",
            ],
        )),
    ),
    (
        "wait inf\n",
        Ok((
            0x72A1EAA19108692A,
            &[
                "op=3 name= r=0,0,0,0 s=0,0,0,0 ne=0 settle=26000000 timeout=600000000 hold=3000000 gap=3000000 steps=9223372036854775808 new=0 occ=1 line=1",
            ],
        )),
    ),
    (
        "wait infinity\n",
        Ok((
            0x72A1EAA19108692A,
            &[
                "op=3 name= r=0,0,0,0 s=0,0,0,0 ne=0 settle=26000000 timeout=600000000 hold=3000000 gap=3000000 steps=9223372036854775808 new=0 occ=1 line=1",
            ],
        )),
    ),
    (
        "wait nan\n",
        Ok((
            0x72A1EAA19108692A,
            &[
                "op=3 name= r=0,0,0,0 s=0,0,0,0 ne=0 settle=26000000 timeout=600000000 hold=3000000 gap=3000000 steps=9223372036854775808 new=0 occ=1 line=1",
            ],
        )),
    ),
    (
        "wait -nan\n",
        Ok((
            0x72A1EAA19108692A,
            &[
                "op=3 name= r=0,0,0,0 s=0,0,0,0 ne=0 settle=26000000 timeout=600000000 hold=3000000 gap=3000000 steps=9223372036854775808 new=0 occ=1 line=1",
            ],
        )),
    ),
    (
        "wait nan(123)\n",
        Ok((
            0x72A1EAA19108692A,
            &[
                "op=3 name= r=0,0,0,0 s=0,0,0,0 ne=0 settle=26000000 timeout=600000000 hold=3000000 gap=3000000 steps=9223372036854775808 new=0 occ=1 line=1",
            ],
        )),
    ),
    (
        "wait 18446744073709551615\n",
        Ok((
            0x72A1EAA19108692A,
            &[
                "op=3 name= r=0,0,0,0 s=0,0,0,0 ne=0 settle=26000000 timeout=600000000 hold=3000000 gap=3000000 steps=9223372036854775808 new=0 occ=1 line=1",
            ],
        )),
    ),
    (
        "wait 18446744073709549568\n",
        Ok((
            0xCC5D0E7B279F9308,
            &[
                "op=3 name= r=0,0,0,0 s=0,0,0,0 ne=0 settle=26000000 timeout=600000000 hold=3000000 gap=3000000 steps=18446744073709549568 new=0 occ=1 line=1",
            ],
        )),
    ),
    (
        "wait 9223372036854775808\n",
        Ok((
            0x72A1EAA19108692A,
            &[
                "op=3 name= r=0,0,0,0 s=0,0,0,0 ne=0 settle=26000000 timeout=600000000 hold=3000000 gap=3000000 steps=9223372036854775808 new=0 occ=1 line=1",
            ],
        )),
    ),
    (
        "wait 9.3e18\n",
        Ok((
            0x8BF8AA6E5D4DE351,
            &[
                "op=3 name= r=0,0,0,0 s=0,0,0,0 ne=0 settle=26000000 timeout=600000000 hold=3000000 gap=3000000 steps=9300000000000000000 new=0 occ=1 line=1",
            ],
        )),
    ),
    (
        "wait 1.8446744073709552e19\n",
        Ok((
            0x72A1EAA19108692A,
            &[
                "op=3 name= r=0,0,0,0 s=0,0,0,0 ne=0 settle=26000000 timeout=600000000 hold=3000000 gap=3000000 steps=9223372036854775808 new=0 occ=1 line=1",
            ],
        )),
    ),
    (
        "wait 2e19\n",
        Ok((
            0x72A1EAA19108692A,
            &[
                "op=3 name= r=0,0,0,0 s=0,0,0,0 ne=0 settle=26000000 timeout=600000000 hold=3000000 gap=3000000 steps=9223372036854775808 new=0 occ=1 line=1",
            ],
        )),
    ),
    (
        "wait 1e19\n",
        Ok((
            0x0F41A88DB7291923,
            &[
                "op=3 name= r=0,0,0,0 s=0,0,0,0 ne=0 settle=26000000 timeout=600000000 hold=3000000 gap=3000000 steps=10000000000000000000 new=0 occ=1 line=1",
            ],
        )),
    ),
    (
        "wait 0.5\n",
        Ok((
            0x98B338FF08EBE295,
            &[
                "op=3 name= r=0,0,0,0 s=0,0,0,0 ne=0 settle=26000000 timeout=600000000 hold=3000000 gap=3000000 steps=1 new=0 occ=1 line=1",
            ],
        )),
    ),
    (
        "wait 0.49999999999999994\n",
        Ok((
            0x98B338FF08EBE295,
            &[
                "op=3 name= r=0,0,0,0 s=0,0,0,0 ne=0 settle=26000000 timeout=600000000 hold=3000000 gap=3000000 steps=1 new=0 occ=1 line=1",
            ],
        )),
    ),
    (
        "wait -0\n",
        Ok((
            0xF0056F2708AD79AA,
            &[
                "op=3 name= r=0,0,0,0 s=0,0,0,0 ne=0 settle=26000000 timeout=600000000 hold=3000000 gap=3000000 steps=0 new=0 occ=1 line=1",
            ],
        )),
    ),
    (
        "wait 26m\n",
        Ok((
            0x0ADDB8E0523EDE25,
            &[
                "op=3 name= r=0,0,0,0 s=0,0,0,0 ne=0 settle=26000000 timeout=600000000 hold=3000000 gap=3000000 steps=26000000 new=0 occ=1 line=1",
            ],
        )),
    ),
    (
        "wait 2g\n",
        Ok((
            0x1546EE21A9E52F5A,
            &[
                "op=3 name= r=0,0,0,0 s=0,0,0,0 ne=0 settle=26000000 timeout=600000000 hold=3000000 gap=3000000 steps=2000000000 new=0 occ=1 line=1",
            ],
        )),
    ),
    (
        "wait 1.5G\n",
        Ok((
            0x6EA6354697A9DD0C,
            &[
                "op=3 name= r=0,0,0,0 s=0,0,0,0 ne=0 settle=26000000 timeout=600000000 hold=3000000 gap=3000000 steps=1500000000 new=0 occ=1 line=1",
            ],
        )),
    ),
    (
        "wait 3e-400\n",
        Ok((
            0xF0056F2708AD79AA,
            &[
                "op=3 name= r=0,0,0,0 s=0,0,0,0 ne=0 settle=26000000 timeout=600000000 hold=3000000 gap=3000000 steps=0 new=0 occ=1 line=1",
            ],
        )),
    ),
    (
        "wait 0x1p4\n",
        Ok((
            0x0E5911FA04153D5A,
            &[
                "op=3 name= r=0,0,0,0 s=0,0,0,0 ne=0 settle=26000000 timeout=600000000 hold=3000000 gap=3000000 steps=16 new=0 occ=1 line=1",
            ],
        )),
    ),
    (
        "wait .5K\n",
        Ok((
            0x666B52362EC48CD7,
            &[
                "op=3 name= r=0,0,0,0 s=0,0,0,0 ne=0 settle=26000000 timeout=600000000 hold=3000000 gap=3000000 steps=500 new=0 occ=1 line=1",
            ],
        )),
    ),
    (
        "wait 5.\n",
        Ok((
            0x111E504A4A11F1A9,
            &[
                "op=3 name= r=0,0,0,0 s=0,0,0,0 ne=0 settle=26000000 timeout=600000000 hold=3000000 gap=3000000 steps=5 new=0 occ=1 line=1",
            ],
        )),
    ),
    (
        "wait 4294967296\n",
        Ok((
            0xA78760C9FA5FA865,
            &[
                "op=3 name= r=0,0,0,0 s=0,0,0,0 ne=0 settle=26000000 timeout=600000000 hold=3000000 gap=3000000 steps=4294967296 new=0 occ=1 line=1",
            ],
        )),
    ),
    (
        "wait 1e308G\n",
        Ok((
            0x72A1EAA19108692A,
            &[
                "op=3 name= r=0,0,0,0 s=0,0,0,0 ne=0 settle=26000000 timeout=600000000 hold=3000000 gap=3000000 steps=9223372036854775808 new=0 occ=1 line=1",
            ],
        )),
    ),
    (
        "wait 1.7976931348623157e308\n",
        Ok((
            0x72A1EAA19108692A,
            &[
                "op=3 name= r=0,0,0,0 s=0,0,0,0 ne=0 settle=26000000 timeout=600000000 hold=3000000 gap=3000000 steps=9223372036854775808 new=0 occ=1 line=1",
            ],
        )),
    ),
    (
        "wait +5\n",
        Ok((
            0x111E504A4A11F1A9,
            &[
                "op=3 name= r=0,0,0,0 s=0,0,0,0 ne=0 settle=26000000 timeout=600000000 hold=3000000 gap=3000000 steps=5 new=0 occ=1 line=1",
            ],
        )),
    ),
    ("wait 5 extra\n", Err("scenario line 1: expected key=value: extra")),
    (
        "off timeout=1\nend\n",
        Ok((
            0x2CE5CEFCCA3F6ED8,
            &[
                "op=5 name= r=0,0,0,0 s=0,0,0,0 ne=0 settle=26000000 timeout=1 hold=3000000 gap=3000000 steps=0 new=0 occ=1 line=1",
                "op=6 name= r=0,0,0,0 s=0,0,0,0 ne=0 settle=26000000 timeout=600000000 hold=3000000 gap=3000000 steps=0 new=0 occ=1 line=2",
            ],
        )),
    ),
    ("off hold=1\n", Err("scenario line 1: option does not apply: hold=1")),
    ("end new\n", Err("scenario line 1: option does not apply: new")),
    ("end x=1\n", Err("scenario line 1: bad option: x=1")),
    (
        "key a gap=0 gap=5\n",
        Ok((
            0xD72F6476BA37CEB4,
            &[
                "op=2 name=a r=0,0,0,0 s=0,0,0,0 ne=0 settle=26000000 timeout=600000000 hold=3000000 gap=5 steps=0 new=0 occ=1 line=1",
            ],
        )),
    ),
    (
        "mark m region=0,0,8,4 region=1,1,1,1\n",
        Ok((
            0x60DFF4FCCA996C5C,
            &[
                "op=4 name=m r=1,1,1,1 s=0,0,0,0 ne=0 settle=26000000 timeout=600000000 hold=3000000 gap=3000000 steps=0 new=0 occ=1 line=1",
            ],
        )),
    ),
    (
        "screen s region=0,0,8,4\nscreen s\nmark s\nmark s\nscreen s new\n",
        Ok((
            0x19E7D0707A3285D2,
            &[
                "op=1 name=s r=0,0,8,4 s=0,0,0,0 ne=0 settle=26000000 timeout=600000000 hold=3000000 gap=3000000 steps=0 new=0 occ=1 line=1",
                "op=1 name=s r=0,0,0,0 s=0,0,0,0 ne=0 settle=26000000 timeout=600000000 hold=3000000 gap=3000000 steps=0 new=0 occ=2 line=2",
                "op=4 name=s r=0,0,0,0 s=0,0,0,0 ne=0 settle=26000000 timeout=600000000 hold=3000000 gap=3000000 steps=0 new=0 occ=1 line=3",
                "op=4 name=s r=0,0,0,0 s=0,0,0,0 ne=0 settle=26000000 timeout=600000000 hold=3000000 gap=3000000 steps=0 new=0 occ=2 line=4",
                "op=1 name=s r=0,0,0,0 s=0,0,0,0 ne=0 settle=26000000 timeout=600000000 hold=3000000 gap=3000000 steps=0 new=1 occ=3 line=5",
            ],
        )),
    ),
    (
        "key star\nkey hash\npress star\nrelease hash\nkey STAR\n",
        Ok((
            0xBF5FE8C3A9AA8174,
            &[
                "op=2 name=* r=0,0,0,0 s=0,0,0,0 ne=0 settle=26000000 timeout=600000000 hold=3000000 gap=3000000 steps=0 new=0 occ=1 line=1",
                "op=2 name=# r=0,0,0,0 s=0,0,0,0 ne=0 settle=26000000 timeout=600000000 hold=3000000 gap=3000000 steps=0 new=0 occ=1 line=2",
                "op=7 name=* r=0,0,0,0 s=0,0,0,0 ne=0 settle=26000000 timeout=600000000 hold=3000000 gap=3000000 steps=0 new=0 occ=1 line=3",
                "op=8 name=# r=0,0,0,0 s=0,0,0,0 ne=0 settle=26000000 timeout=600000000 hold=3000000 gap=3000000 steps=0 new=0 occ=1 line=4",
                "op=2 name=STAR r=0,0,0,0 s=0,0,0,0 ne=0 settle=26000000 timeout=600000000 hold=3000000 gap=3000000 steps=0 new=0 occ=1 line=5",
            ],
        )),
    ),
    (
        "screen x # comment = here\n",
        Ok((
            0x867649C5F03BEA2A,
            &[
                "op=1 name=x r=0,0,0,0 s=0,0,0,0 ne=0 settle=26000000 timeout=600000000 hold=3000000 gap=3000000 steps=0 new=0 occ=1 line=1",
            ],
        )),
    ),
    (
        "screen x#y\n",
        Ok((
            0x867649C5F03BEA2A,
            &[
                "op=1 name=x r=0,0,0,0 s=0,0,0,0 ne=0 settle=26000000 timeout=600000000 hold=3000000 gap=3000000 steps=0 new=0 occ=1 line=1",
            ],
        )),
    ),
    (
        "screen x\nkey lsk\n\n\nend\n",
        Ok((
            0xAE1531768EE53E71,
            &[
                "op=1 name=x r=0,0,0,0 s=0,0,0,0 ne=0 settle=26000000 timeout=600000000 hold=3000000 gap=3000000 steps=0 new=0 occ=1 line=1",
                "op=2 name=lsk r=0,0,0,0 s=0,0,0,0 ne=0 settle=26000000 timeout=600000000 hold=3000000 gap=3000000 steps=0 new=0 occ=1 line=2",
                "op=6 name= r=0,0,0,0 s=0,0,0,0 ne=0 settle=26000000 timeout=600000000 hold=3000000 gap=3000000 steps=0 new=0 occ=1 line=5",
            ],
        )),
    ),
    (
        "screen x.y-z_1 settle=0 timeout=0\n",
        Ok((
            0xD34AC0FCBF44DA17,
            &[
                "op=1 name=x.y-z_1 r=0,0,0,0 s=0,0,0,0 ne=0 settle=0 timeout=0 hold=3000000 gap=3000000 steps=0 new=0 occ=1 line=1",
            ],
        )),
    ),
    (
        "screen x expect=0xffffffffffffffff,FFFFFFFFFFFFFFFFF, -1\n",
        Err("scenario line 1: expected key=value: -1"),
    ),
    (
        "screen x expect=abc def\n",
        Err("scenario line 1: expected key=value: def"),
    ),
    (
        "screen x expect=12 expect=34\n",
        Ok((
            0x54F5713AC47A203D,
            &[
                "op=1 name=x r=0,0,0,0 s=0,0,0,0 ne=1 e=0000000000000034 settle=26000000 timeout=600000000 hold=3000000 gap=3000000 steps=0 new=0 occ=1 line=1",
            ],
        )),
    ),
    (
        "screen x still=0,0,8,4 region=7,3,1,1\n",
        Ok((
            0x15FB0BF49F483ED2,
            &[
                "op=1 name=x r=7,3,1,1 s=0,0,8,4 ne=0 settle=26000000 timeout=600000000 hold=3000000 gap=3000000 steps=0 new=0 occ=1 line=1",
            ],
        )),
    ),
    (
        "screen x region=7,3,2,1\n",
        Err("scenario line 1: region outside the view"),
    ),
    (
        "screen x still=0,4,1,1\n",
        Err("scenario line 1: still outside the view"),
    ),
    (
        "xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx\n",
        Err("scenario line 1: line too long"),
    ),
    (
        "xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx\n",
        Err(
            "scenario line 1: unknown command: xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx",
        ),
    ),
    (
        "screen x settle=1 settle=2 settle=3 settle=4 settle=5 settle=6 settle=7 settle=8 settle=9 settle=10 settle=11 settle=12 settle=13 settle=14 settle=15 settle=16 settle=17 settle=18 settle=19 settle=20 settle=21 settle=22 settle=23 settle=24 settle=25 frob\n",
        Ok((
            0x4D3ECB450A3E3443,
            &[
                "op=1 name=x r=0,0,0,0 s=0,0,0,0 ne=0 settle=22 timeout=600000000 hold=3000000 gap=3000000 steps=0 new=0 occ=1 line=1",
            ],
        )),
    ),
    (
        "screen idle region=0,2,8,2 still=0,1,8,3 settle=4M timeout=50M expect=0x1,ABCD\nkey lsk hold=3M\nwait 5M\nmark x region=0,0,2,2\noff timeout=9G\nend\n",
        Ok((
            0xD007E545A5751D79,
            &[
                "op=1 name=idle r=0,2,8,2 s=0,1,8,3 ne=2 e=0000000000000001 e=000000000000ABCD settle=4000000 timeout=50000000 hold=3000000 gap=3000000 steps=0 new=0 occ=1 line=1",
                "op=2 name=lsk r=0,0,0,0 s=0,0,0,0 ne=0 settle=26000000 timeout=600000000 hold=3000000 gap=3000000 steps=0 new=0 occ=1 line=2",
                "op=3 name= r=0,0,0,0 s=0,0,0,0 ne=0 settle=26000000 timeout=600000000 hold=3000000 gap=3000000 steps=5000000 new=0 occ=1 line=3",
                "op=4 name=x r=0,0,2,2 s=0,0,0,0 ne=0 settle=26000000 timeout=600000000 hold=3000000 gap=3000000 steps=0 new=0 occ=1 line=4",
                "op=5 name= r=0,0,0,0 s=0,0,0,0 ne=0 settle=26000000 timeout=9000000000 hold=3000000 gap=3000000 steps=0 new=0 occ=1 line=5",
                "op=6 name= r=0,0,0,0 s=0,0,0,0 ne=0 settle=26000000 timeout=600000000 hold=3000000 gap=3000000 steps=0 new=0 occ=1 line=6",
            ],
        )),
    ),
    (
        "screen a\nmark a\nscreen b\nscreen a\nscreen a\n",
        Ok((
            0xC785D8D1A2AEB2CC,
            &[
                "op=1 name=a r=0,0,0,0 s=0,0,0,0 ne=0 settle=26000000 timeout=600000000 hold=3000000 gap=3000000 steps=0 new=0 occ=1 line=1",
                "op=4 name=a r=0,0,0,0 s=0,0,0,0 ne=0 settle=26000000 timeout=600000000 hold=3000000 gap=3000000 steps=0 new=0 occ=1 line=2",
                "op=1 name=b r=0,0,0,0 s=0,0,0,0 ne=0 settle=26000000 timeout=600000000 hold=3000000 gap=3000000 steps=0 new=0 occ=1 line=3",
                "op=1 name=a r=0,0,0,0 s=0,0,0,0 ne=0 settle=26000000 timeout=600000000 hold=3000000 gap=3000000 steps=0 new=0 occ=2 line=4",
                "op=1 name=a r=0,0,0,0 s=0,0,0,0 ne=0 settle=26000000 timeout=600000000 hold=3000000 gap=3000000 steps=0 new=0 occ=3 line=5",
            ],
        )),
    ),
];
