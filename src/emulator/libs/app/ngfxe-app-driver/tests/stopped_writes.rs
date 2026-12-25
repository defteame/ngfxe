// SPDX-License-Identifier: MPL-2.0

//! A phone stopped while it writes to its flash, on a computer that runs it far below real time: it may finish first
//! (`Phone::settle`). A synthetic program writes the "file" (no firmware byte in git); the clock is the test's own, so
//! the computer is as slow on every machine.

#![cfg(all(feature = "native", not(target_arch = "wasm32")))]
#![allow(
    clippy::large_stack_frames,
    reason = "a session's options and inputs on the test thread's stack"
)]

use std::cell::Cell;

use ngfxe_app_driver::driver::{FrameHeader, Given, Host, Job, Launch, PageEvent, Persist, Phone, Ports};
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

/// The program: it copies itself to the RAM (the flash cannot be read while it programs) and writes the halfwords one
/// by one, with a pause after each; then it does nothing more.
fn writer() -> Vec<u8> {
    let mut img = vec![0xFFu8; 0x300];
    let mut put = |off: usize, w: u32| img[off..off + 4].copy_from_slice(&w.to_be_bytes());
    put(0x100, 0xEA00_003E); // B 0x01000200
    let code: [u32; 27] = [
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
        0xE351_0020, //     cmp   r1, #32            HALFWORDS
        0x1AFF_FFF2, //     bne   2b
        0xEAFF_FFFE, // 4:  b     4b
    ];
    for (i, &w) in code.iter().enumerate() {
        put(0x200 + 4 * i, w);
    }
    img
}

/// The clock's way at a look that makes the computer five times slower than real time, microseconds.
const SLOW_US: u64 = 42_000;

/// A computer whose clock goes on by `look` microseconds each time it is looked at.
struct Slow {
    now: Cell<u64>,
    look: u64,
}

impl Host for Slow {
    fn wall_us(&self) -> u64 {
        self.now.set(self.now.get() + self.look);
        self.now.get()
    }
    fn unix(&self) -> i64 {
        1_790_000_000
    }
    fn post(&mut self, _: PageEvent) {}
    fn frame(&mut self, _: &FrameHeader, _: &[u8]) {}
    fn pcm(&mut self, _: u64, _: &[i16]) {}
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

fn started(h: &mut Slow) -> Box<Phone<TcpEndpoint>> {
    let mut options = SessionOptions::default();
    options.media.image = Some(ImageSource::Firmware(HostPath(String::from("synthetic.img"))));
    options.board.id = Some(String::from("rm37"));
    let launch = Box::new(Launch {
        options,
        inputs: SessionInputs {
            image: Some(Ok(writer())),
            ..SessionInputs::default()
        },
        face: Face::default(),
        map: KeyMap::builtin(),
        dir: String::from("phone"),
        keep: Some((String::from("phone/media/upp.nor"), String::from("phone/rtc.txt"))),
        as_kept: true,
        replay: None,
        snapshots: Vec::new(),
        sound: false,
        keep_live: false,
        xlat_profiles: Vec::new(),
        xlat_store: None,
        plugs: Vec::new(),
        sensors: Vec::new(),
        takes: Vec::new(),
        sounds_kept: 0,
        buzzer: BuzzerChoice::default(),
        ota: Vec::new(),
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
    let file = &flash[FILE..FILE + 2 * usize::from(HALFWORDS)];
    file.as_chunks::<2>()
        .0
        .iter()
        .map(|b| u16::from_be_bytes(*b))
        .take_while(|w| *w != 0xFFFF)
        .collect()
}

/// The computer runs the phone five times slower than real time, and the file takes the phone 0.8 s: 4 s here.
#[test]
fn a_phone_stopped_as_it_writes_finishes_on_a_slow_computer_too() {
    let mut h = Slow {
        now: Cell::new(0),
        look: 1_000,
    };
    let mut p = started(&mut h);
    for _ in 0..10_000 {
        if written(&p).len() >= 4 {
            break;
        }
        let _ = p.step(&mut h);
    }
    assert_eq!(written(&p).len(), 4, "stopped with most of the file still to come");

    h.look = SLOW_US;
    let (wall, guest) = (h.now.get(), p.session().status().guest_us);
    p.settle(&mut h);
    let wall = h.now.get() - wall;
    let guest = p.session().status().guest_us - guest;
    assert!((4 * guest..6 * guest).contains(&wall), "{wall} us for {guest} us");
    assert_eq!(written(&p), (0..HALFWORDS).collect::<Vec<u16>>(), "the file, whole");
    assert!(wall < 14_500_000, "let go once its flash is quiet: {wall} us");
}
