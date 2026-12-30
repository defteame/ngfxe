// SPDX-License-Identifier: MPL-2.0

//! A phone stopped while it writes to its flash, on a computer that runs it far below real time: it may finish first
//! (`Phone::settle`). A synthetic program writes the "file" (no firmware byte in git); the clock is the test's own, so
//! the computer is as slow on every machine. The last test runs a die (RH-20 04.08, the newest in the cache of `ngfxe
//! factory`), which it starts twice, so it runs in an optimised build, in the default tier's `desktop-trials` step. It
//! skips loudly without the die, and fails instead under `NGFXE_REQUIRE_CORPUS`.

#![cfg(all(feature = "native", not(target_arch = "wasm32")))]
#![allow(
    clippy::disallowed_methods,
    clippy::large_stack_frames,
    reason = "a trial: its die's file; a session's options and inputs on the test thread's stack"
)]

mod support;

use std::cell::Cell;

use ngfxe_app_driver::driver::{FrameHeader, Given, Host, Job, Launch, PageEvent, Persist, Phone, Ports};
use ngfxe_app_model::command::PhoneCmd;
use ngfxe_app_model::keymap::KeyMap;
use ngfxe_app_model::options::BuzzerChoice;
use ngfxe_app_proto::face::Face;
use ngfxe_emu_proto::common::HostPath;
use ngfxe_emu_proto::options::{ImageSource, SessionOptions};
use ngfxe_emu_session::SessionInputs;
use ngfxe_hostlink::TcpEndpoint;

/// Where the program writes, from the flash's start, and how many halfwords: each is its own number.
const FILE: usize = 0x0080_0000;
const HALFWORDS: u16 = 32;
/// A file that is not through in fifteen seconds of a slow computer.
const LONG: u16 = 1024;

/// The program: it counts down where `late`, copies itself to the RAM (the flash cannot be read while it programs) and
/// writes the `halfwords` one by one, with a pause after each; then it does nothing more.
fn writer(halfwords: u16, late: bool) -> Vec<u8> {
    let count = if late { 0xE3A0_3648 } else { 0xE3A0_3001 };
    let compare = match halfwords {
        HALFWORDS => 0xE351_0020,
        LONG => 0xE351_0B01,
        n => panic!("no compare for {n} halfwords"),
    };
    let mut img = vec![0xFFu8; 0x300];
    let mut put = |off: usize, w: u32| img[off..off + 4].copy_from_slice(&w.to_be_bytes());
    put(0x100, 0xEA00_003E); // B 0x01000200
    let code: [u32; 30] = [
        count,       //     mov   r3, #0x04800000    the phone's start, or #1
        0xE253_3001, // 0:  subs  r3, r3, #1
        0x1AFF_FFFD, //     bne   0b
        0xE28F_0018, //     add   r0, pc, #24        the routine
        0xE3A0_1901, //     mov   r1, #0x4000
        0xE3A0_2013, //     mov   r2, #19            its words
        0xE490_3004, // 1:  ldr   r3, [r0], #4
        0xE481_3004, //     str   r3, [r1], #4
        0xE252_2001, //     subs  r2, r2, #1
        0x1AFF_FFFB, //     bne   1b
        0xE3A0_F901, //     mov   pc, #0x4000
        0xE3A0_0506, //     mov   r0, #0x01800000    the file
        0xE3A0_1000, //     mov   r1, #0
        0xE3A0_4401, //     mov   r4, #0x01000000
        0xE284_5C05, //     add   r5, r4, #0x500
        0xE284_4C0A, //     add   r4, r4, #0xA00
        0xE3A0_20AA, // 2:  mov   r2, #0xAA          the flash's two unlock cycles
        0xE1C4_2ABA, //     strh  r2, [r4, #0xAA]
        0xE3A0_2055, //     mov   r2, #0x55
        0xE1C5_25B4, //     strh  r2, [r5, #0x54]
        0xE3A0_20A0, //     mov   r2, #0xA0          program the next word
        0xE1C4_2ABA, //     strh  r2, [r4, #0xAA]
        0xE0C0_10B2, //     strh  r1, [r0], #2
        0xE3A0_3805, //     mov   r3, #0x50000       the pause
        0xE253_3001, // 3:  subs  r3, r3, #1
        0x1AFF_FFFD, //     bne   3b
        0xE281_1001, //     add   r1, r1, #1
        compare,     //     cmp   r1, #halfwords
        0x1AFF_FFF2, //     bne   2b
        0xEAFF_FFFE, // 4:  b     4b
    ];
    for (i, &w) in code.iter().enumerate() {
        put(0x200 + 4 * i, w);
    }
    img
}

/// The clock's way at a look that makes the computer five times slower than real time, microseconds.
const SLOW_US: u64 = 51_000;
/// The same for one that is twice as fast as real time.
const FAST_US: u64 = 5_100;

/// A computer whose clock goes on by `look` microseconds each time it is looked at, and what the page heard and was
/// shown of the phone.
struct Slow {
    now: Cell<u64>,
    look: u64,
    sound: usize,
    shown: usize,
    /// The phone's screen as the page has it.
    screen: Vec<u8>,
}

impl Slow {
    fn new() -> Self {
        Self {
            now: Cell::new(0),
            look: 1_000,
            sound: 0,
            shown: 0,
            screen: Vec::new(),
        }
    }
}

impl Host for Slow {
    fn wall_us(&self) -> u64 {
        self.now.set(self.now.get() + self.look);
        self.now.get()
    }
    fn unix(&self) -> i64 {
        1_790_000_000
    }
    fn post(&mut self, e: PageEvent) {
        self.shown += usize::from(matches!(e, PageEvent::Status(_) | PageEvent::Lights(_)));
    }
    fn frame(&mut self, _: &FrameHeader, rgb: &[u8]) {
        self.shown += 1;
        self.screen = rgb.to_vec();
    }
    fn pcm(&mut self, _: u64, samples: &[i16], _: &[i16]) {
        self.sound += samples.len();
    }
    fn audio_flush(&mut self) {}
    fn persist(&mut self, _: &Persist<'_>) -> Result<Given, String> {
        Ok(Given::Kept)
    }
    fn job(&mut self, _: Job) {}
    fn download(&mut self, _: &str, _: Vec<u8>) {}
    fn storage_waits(&self) -> bool {
        false
    }
}

/// When the die shows its idle screen, its first start too, microseconds of its own time.
const IDLE_US: u64 = 20_000_000;

fn started(h: &mut Slow, halfwords: u16, late: bool) -> Box<Phone<TcpEndpoint>> {
    let mut options = SessionOptions::default();
    options.media.image = Some(ImageSource::Firmware(HostPath(String::from("synthetic.img"))));
    options.board.id = Some(String::from("rm37"));
    let image = Some(Ok(writer(halfwords, late)));
    opened(
        h,
        options,
        SessionInputs {
            image,
            ..SessionInputs::default()
        },
    )
}

/// The phone whose memory is `flash`, a die's.
fn switched_on(h: &mut Slow, flash: Vec<u8>) -> Box<Phone<TcpEndpoint>> {
    let mut options = SessionOptions::default();
    options.media.image = Some(ImageSource::Flash(HostPath(String::from("kept.nor"))));
    opened(
        h,
        options,
        SessionInputs {
            image: Some(Ok(flash)),
            builtin_signatures: true,
            ..SessionInputs::default()
        },
    )
}

fn opened(h: &mut Slow, options: SessionOptions, inputs: SessionInputs) -> Box<Phone<TcpEndpoint>> {
    let launch = Box::new(Launch {
        options,
        inputs,
        face: Face::default(),
        map: KeyMap::builtin(),
        dir: String::from("phone"),
        keep: Some((String::from("phone/media/upp.nor"), String::from("phone/rtc.txt"))),
        as_kept: true,
        replay: None,
        snapshots: Vec::new(),
        sound: true,
        keep_live: false,
        xlat_profiles: Vec::new(),
        xlat_store: None,
        moment: None,
        plugs: Vec::new(),
        sensors: Vec::new(),
        left: None,
        takes: Vec::new(),
        sounds_kept: 0,
        buzzer: BuzzerChoice::default(),
        ota: Vec::new(),
        mailbox: None,
        fast_start: None,
        ports: Ports::default(),
    });
    match Phone::open(*launch, h) {
        Ok(p) => Box::new(p),
        Err(why) => panic!("the phone did not open: {why:?}"),
    }
}

/// The halfwords of the file the flash holds.
fn written(p: &Phone<TcpEndpoint>) -> Vec<u16> {
    let media = p.session().media();
    let flash = media[0].1.whole().expect("the flash");
    let file = &flash[FILE..FILE + 2 * usize::from(LONG)];
    file.as_chunks::<2>()
        .0
        .iter()
        .map(|b| u16::from_be_bytes(*b))
        .take_while(|w| *w != 0xFFFF)
        .collect()
}

/// The phone with the first four halfwords of its file written, on a computer that is slow from here on: in the first
/// seconds after it was switched on, or `late`, after them.
fn writing(h: &mut Slow, halfwords: u16, late: bool) -> Box<Phone<TcpEndpoint>> {
    let mut p = started(h, halfwords, late);
    for _ in 0..10_000 {
        if written(&p).len() >= 4 {
            break;
        }
        let _ = p.step(h);
    }
    assert_eq!(written(&p).len(), 4, "stopped with most of the file still to come");
    let guest = p.session().status().guest_us;
    assert_eq!(guest > 5_000_000, late, "{guest} us since it was switched on");
    h.look = SLOW_US;
    p
}

/// The computer runs the phone five times slower than real time, and the file takes the phone 0.8 s: 4 s here.
#[test]
fn a_phone_stopped_as_it_writes_finishes_on_a_slow_computer_too() {
    let mut h = Slow::new();
    let mut p = writing(&mut h, HALFWORDS, true);
    let (wall, guest) = (h.now.get(), p.session().status().guest_us);
    p.settle(&mut h);
    let wall = h.now.get() - wall;
    let guest = p.session().status().guest_us - guest;
    assert!((4 * guest..6 * guest).contains(&wall), "{wall} us for {guest} us");
    assert_eq!(written(&p), (0..HALFWORDS).collect::<Vec<u16>>(), "the file, whole");
    assert!(wall < 14_500_000, "let go once its flash is quiet: {wall} us");
}

/// As the browser's loop does it, one step after another. Nothing is heard of the phone meanwhile, and nothing of it is
/// shown anew: a paused one never looks as if it ran again.
#[test]
fn a_phone_that_finishes_its_file_is_neither_heard_nor_shown() {
    for paused in [false, true] {
        let mut h = Slow::new();
        let mut p = writing(&mut h, HALFWORDS, false);
        assert!(h.sound > 0 && h.shown > 0, "a running phone is heard and shown");
        if paused {
            p.command(PhoneCmd::Pause(true), &mut h);
        }
        (h.look, h.sound, h.shown) = (100, 0, 0);
        assert!(p.settle_begin(&mut h), "paused {paused}: it has something to finish");
        while !p.settled(&h) {
            let _ = p.step(&mut h);
        }
        assert_eq!(
            written(&p),
            (0..HALFWORDS).collect::<Vec<u16>>(),
            "paused {paused}: the file, whole"
        );
        assert_eq!((h.sound, h.shown), (0, 0), "paused {paused}: heard, shown");
    }
}

/// A phone that writes on is stopped, `late` or in the first seconds after it was switched on, running or `paused`: it is
/// let go after `most` microseconds of the wall.
fn let_go(late: bool, paused: bool, most: u64) {
    let mut h = Slow::new();
    let mut p = writing(&mut h, LONG, late);
    if paused {
        p.command(PhoneCmd::Pause(true), &mut h);
    }
    let wall = h.now.get();
    p.settle(&mut h);
    let wall = h.now.get() - wall;
    assert!(
        (most..most + 1_500_000).contains(&wall),
        "late {late}, paused {paused}: {wall} us"
    );
    assert!(
        written(&p).len() < usize::from(LONG),
        "late {late}, paused {paused}: still writing"
    );
}

/// After fifteen seconds of the wall, a paused one after no more than that.
#[test]
fn a_phone_that_writes_on_is_let_go_at_last() {
    let_go(true, true, 15_000_000);
}

/// A computer that is faster than real time gives a file more of the phone's time in the same fifteen seconds: one that
/// grows for over twenty is whole.
#[test]
fn a_long_file_is_whole_on_a_fast_computer() {
    let mut h = Slow::new();
    let mut p = writing(&mut h, LONG, true);
    h.look = FAST_US;
    let from = p.session().status().guest_us;
    p.settle(&mut h);
    let guest = p.session().status().guest_us - from;
    assert!(guest > 20_000_000, "{guest} us of its own time");
    assert_eq!(written(&p), (0..LONG).collect::<Vec<_>>());
}

/// One stopped in the first seconds after it was switched on, after five.
#[test]
fn a_phone_that_writes_on_as_it_starts_is_let_go_sooner() {
    for paused in [false, true] {
        let_go(false, paused, 5_000_000);
    }
}

/// A phone let go in the first seconds of its first start, as it still sets its memory up, has a memory it starts from: it
/// comes to the idle screen of a phone that was left alone.
#[test]
#[ignore = "a firmware trial: the default tier's desktop-trials step (cargo xtask validate --tier default)"]
fn a_phone_let_go_as_it_starts_comes_to_its_idle_screen_the_next_time() {
    let Some(die) = support::die_or_skip("a phone let go as it starts") else {
        return;
    };
    let die = std::fs::read(&die).unwrap_or_else(|e| panic!("{}: {e}", die.display()));
    let run_to = |p: &mut Phone<TcpEndpoint>, h: &mut Slow, us: u64| {
        for _ in 0..100_000 {
            if p.session().status().guest_us >= us {
                return;
            }
            let _ = p.step(h);
        }
        panic!("it does not run on: {} us", p.session().status().guest_us);
    };
    // side by side, each on a thread of its own: neither needs the other
    let (again, idle) = std::thread::scope(|threads| {
        let alone = threads.spawn(|| {
            let mut h = Slow::new();
            let mut p = switched_on(&mut h, die.clone());
            run_to(&mut p, &mut h, IDLE_US);
            h.screen
        });

        let mut h = Slow::new();
        let mut p = switched_on(&mut h, die.clone());
        run_to(&mut p, &mut h, 1_000_000);
        h.look = SLOW_US;
        let wall = h.now.get();
        p.settle(&mut h);
        let wall = h.now.get() - wall;
        assert!((5_000_000..6_500_000).contains(&wall), "still writing: {wall} us");
        p.close(&mut h);
        let kept = p.kept_medium().into_owned();

        let mut h = Slow::new();
        let mut p = switched_on(&mut h, kept);
        run_to(&mut p, &mut h, IDLE_US);
        (h.screen, alone.join().expect("the phone left alone"))
    });
    assert!(again == idle, "another screen than the idle one");
}
