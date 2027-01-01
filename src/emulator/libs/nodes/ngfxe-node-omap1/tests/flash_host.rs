// SPDX-License-Identifier: MPL-2.0

//! The flash loader's host against a loader of the test's own: the start and its greeting, the data block by block, an
//! answer's error, the restart, and a call that never returns.

#![expect(clippy::unwrap_used, reason = "test code")]

mod support;

use ngfxe_node_omap1::flash_host::{
    ChipFiles, FlashHost, LoaderFault, Message, area, division, lay_chip, message, program, state,
};
use ngfxe_node_omap1::{Omap1Node, SDRAM_BASE, config::Start};
use support::{bytes, ms, node_of};

/// Where the loader keeps what it was given, in place of a medium.
const MEDIUM: u32 = 0x1100_0000;

/// A loader for the host's side of the calls, by its bytes' place: it checks a block's number, answers a block before
/// it takes it, and copies the data to [`MEDIUM`]. Its state is at `+0x94`: the block size, the next number, the bytes
/// to come, the state, four services, the next byte's place.
const LOADER: &[(usize, u32)] = &[
    (0x080, 0x7432_1987), // the entries' block
    (0x084, 0x1000_0150), // the message's
    (0x088, 0x1000_00C4), // the start's
    (0x08C, 0x0000_0000),
    (0x090, 0x1000_02A4), // its data's
    (0x0C4, 0xE92D_4010), // start: push {r4, lr}
    (0x0C8, 0xE24D_D008), // sub sp, sp, #8
    (0x0CC, 0xE24F_4040), // sub r4, pc, #64
    (0x0D0, 0xE59D_C010), // ldr ip, [sp, #16]
    (0x0D4, 0xE284_E010), // add lr, r4, #16
    (0x0D8, 0xE88E_1007), // stm lr, {r0, r1, r2, ip}
    (0x0DC, 0xE3A0_10E0), // mov r1, #224
    (0x0E0, 0xE584_100C), // str r1, [r4, #12]
    (0x0E4, 0xE1A0_C000), // mov ip, r0
    (0x0E8, 0xE1A0_000D), // mov r0, sp
    (0x0EC, 0xE1A0_E00F), // mov lr, pc
    (0x0F0, 0xE12F_FF1C), // bx ip
    (0x0F4, 0xE59D_0000), // ldr r0, [sp]
    (0x0F8, 0xE3A0_10F0), // mov r1, #240
    (0x0FC, 0xE3A0_2000), // mov r2, #0
    (0x100, 0xE3A0_3002), // mov r3, #2
    (0x104, 0xEB00_0005), // bl +0x120
    (0x108, 0xE594_C014), // ldr ip, [r4, #20]
    (0x10C, 0xE1A0_E00F), // mov lr, pc
    (0x110, 0xE12F_FF1C), // bx ip
    (0x114, 0xE28D_D008), // add sp, sp, #8
    (0x118, 0xE8BD_4010), // pop {r4, lr}
    (0x11C, 0xE12F_FF1E), // bx lr
    (0x120, 0xE3A0_206F), // head: mov r2, #111
    (0x124, 0xE5C0_2003), // strb r2, [r0, #3]
    (0x128, 0xE3A0_2000), // mov r2, #0
    (0x12C, 0xE5C0_2004), // strb r2, [r0, #4]
    (0x130, 0xE283_3004), // add r3, r3, #4
    (0x134, 0xE5C0_3005), // strb r3, [r0, #5]
    (0x138, 0xE5C0_1009), // strb r1, [r0, #9]
    (0x13C, 0xE5C0_200A), // strb r2, [r0, #10]
    (0x140, 0xE5C0_200B), // strb r2, [r0, #11]
    (0x144, 0xE580_200C), // str r2, [r0, #12]
    (0x148, 0xE580_2010), // str r2, [r0, #16]
    (0x14C, 0xE12F_FF1E), // bx lr
    (0x150, 0xE92D_40F0), // message: push {r4, r5, r6, r7, lr}
    (0x154, 0xE24D_D004), // sub sp, sp, #4
    (0x158, 0xE1A0_6000), // mov r6, r0
    (0x15C, 0xE24F_40D0), // sub r4, pc, #208
    (0x160, 0xE1A0_000D), // mov r0, sp
    (0x164, 0xE594_C010), // ldr ip, [r4, #16]
    (0x168, 0xE1A0_E00F), // mov lr, pc
    (0x16C, 0xE12F_FF1C), // bx ip
    (0x170, 0xE59D_5000), // ldr r5, [sp]
    (0x174, 0xE5D6_7009), // ldrb r7, [r6, #9]
    (0x178, 0xE227_1020), // eor r1, r7, #32
    (0x17C, 0xE1A0_0005), // mov r0, r5
    (0x180, 0xE3A0_3002), // mov r3, #2
    (0x184, 0xE357_004B), // cmp r7, #75
    (0x188, 0x03A0_300A), // moveq r3, #10
    (0x18C, 0xEBFF_FFE3), // bl +0x120
    (0x190, 0xE357_004A), // cmp r7, #74
    (0x194, 0x0A00_0015), // beq +0x1F0
    (0x198, 0xE357_004B), // cmp r7, #75
    (0x19C, 0x0A00_0020), // beq +0x224
    (0x1A0, 0xE357_0005), // cmp r7, #5
    (0x1A4, 0x05D4_000C), // ldrbeq r0, [r4, #12]
    (0x1A8, 0x05C5_000A), // strbeq r0, [r5, #10]
    (0x1AC, 0xE357_0004), // cmp r7, #4
    (0x1B0, 0x0A00_0006), // beq +0x1D0
    (0x1B4, 0xE1A0_0005), // answer: mov r0, r5
    (0x1B8, 0xE594_C014), // ldr ip, [r4, #20]
    (0x1BC, 0xE1A0_E00F), // mov lr, pc
    (0x1C0, 0xE12F_FF1C), // bx ip
    (0x1C4, 0xE28D_D004), // out: add sp, sp, #4
    (0x1C8, 0xE8BD_40F0), // pop {r4, r5, r6, r7, lr}
    (0x1CC, 0xE12F_FF1E), // bx lr
    (0x1D0, 0xE1A0_0005), // again: mov r0, r5
    (0x1D4, 0xE594_C018), // ldr ip, [r4, #24]
    (0x1D8, 0xE1A0_E00F), // mov lr, pc
    (0x1DC, 0xE12F_FF1C), // bx ip
    (0x1E0, 0xE594_C01C), // ldr ip, [r4, #28]
    (0x1E4, 0xE1A0_E00F), // mov lr, pc
    (0x1E8, 0xE12F_FF1C), // bx ip
    (0x1EC, 0xEAFF_FFF4), // b +0x1C4
    (0x1F0, 0xE3A0_3004), // begin: mov r3, #4
    (0x1F4, 0xE286_200C), // add r2, r6, #12
    (0x1F8, 0xE3A0_0000), // mov r0, #0
    (0x1FC, 0xE4D2_1001), // ldrb r1, [r2], #1
    (0x200, 0xE181_0400), // orr r0, r1, r0, lsl #8
    (0x204, 0xE253_3001), // subs r3, r3, #1
    (0x208, 0x1AFF_FFFB), // bne +0x1FC
    (0x20C, 0xE584_0008), // str r0, [r4, #8]
    (0x210, 0xE3A0_0001), // mov r0, #1
    (0x214, 0xE584_0004), // str r0, [r4, #4]
    (0x218, 0xE59F_0080), // ldr r0, [pc, #128]
    (0x21C, 0xE584_0020), // str r0, [r4, #32]
    (0x220, 0xEAFF_FFE3), // b +0x1B4
    (0x224, 0xE3A0_00FE), // block: mov r0, #254
    (0x228, 0xE584_000C), // str r0, [r4, #12]
    (0x22C, 0xE5D6_000B), // ldrb r0, [r6, #11]
    (0x230, 0xE5C5_000B), // strb r0, [r5, #11]
    (0x234, 0xE594_1004), // ldr r1, [r4, #4]
    (0x238, 0xE150_0001), // cmp r0, r1
    (0x23C, 0x13A0_0001), // movne r0, #1
    (0x240, 0x15C5_0010), // strbne r0, [r5, #16]
    (0x244, 0x1AFF_FFDA), // bne +0x1B4
    (0x248, 0xE281_1001), // add r1, r1, #1
    (0x24C, 0xE584_1004), // str r1, [r4, #4]
    (0x250, 0xE5D6_000E), // ldrb r0, [r6, #14]
    (0x254, 0xE5D6_100F), // ldrb r1, [r6, #15]
    (0x258, 0xE181_7400), // orr r7, r1, r0, lsl #8
    (0x25C, 0xE594_1008), // ldr r1, [r4, #8]
    (0x260, 0xE051_1007), // subs r1, r1, r7
    (0x264, 0xE584_1008), // str r1, [r4, #8]
    (0x268, 0x03A0_00FC), // moveq r0, #252
    (0x26C, 0x0584_000C), // streq r0, [r4, #12]
    (0x270, 0xE1A0_0005), // mov r0, r5
    (0x274, 0xE594_C018), // ldr ip, [r4, #24]
    (0x278, 0xE1A0_E00F), // mov lr, pc
    (0x27C, 0xE12F_FF1C), // bx ip
    (0x280, 0xE286_2014), // add r2, r6, #20
    (0x284, 0xE594_3020), // ldr r3, [r4, #32]
    (0x288, 0xE4D2_0001), // ldrb r0, [r2], #1
    (0x28C, 0xE4C3_0001), // strb r0, [r3], #1
    (0x290, 0xE257_7001), // subs r7, r7, #1
    (0x294, 0x1AFF_FFFB), // bne +0x288
    (0x298, 0xE584_3020), // str r3, [r4, #32]
    (0x29C, 0xEAFF_FFC8), // b +0x1C4
    (0x2A0, 0x0000_0000), // medium: .word 0
    (0x2A4, 0xE3A0_0411), // data: mov r0, #0x11000000
    (0x2A8, 0xE50F_0010), // str r0, medium
    (0x2AC, 0xE12F_FF1E), // bx lr
];

fn loader() -> Box<[u8]> {
    let end = LOADER.last().unwrap().0 + 4;
    let mut words = vec![0; end / 4];
    for &(at, w) in LOADER {
        words[at / 4] = w;
    }
    bytes(&words)
}

/// The loader with a start of its own before the other: it prints through the seventh service, four values in its text,
/// the last of them on the stack.
fn printing_loader() -> Box<[u8]> {
    let more = [
        0xE92D_400F, // push {r0, r1, r2, r3, lr}
        0xE59D_C01C, // ldr ip, [sp, #28]
        0xE3A0_E007, // mov lr, #7
        0xE52D_E004, // str lr, [sp, #-4]!
        0xE28F_0024, // add r0, pc, #36, the text
        0xE3E0_1004, // mvn r1, #4
        0xE3A0_20AB, // mov r2, #171
        0xE28F_3010, // add r3, pc, #16, the name
        0xE1A0_E00F, // mov lr, pc
        0xE12F_FF1C, // bx ip
        0xE28D_D004, // add sp, sp, #4
        0xE8BD_400F, // pop {r0, r1, r2, r3, lr}
        0xEAFF_FF77, // b +0xC4
    ];
    let mut l = loader().into_vec();
    let at = l.len() as u32;
    assert_eq!(at, 0x2B0);
    l.extend(bytes(&more));
    l.extend(b"chip\0\0\0\0\n%d, 0x%04X <%s> %02lu\n\nopen %");
    l.extend([0; 4]);
    l[0x88..0x8C].copy_from_slice(&(SDRAM_BASE + at).to_le_bytes());
    l.into()
}

fn started(payload: &[u8]) -> (Omap1Node, FlashHost, Message) {
    let mut n = node_of(Start::default());
    let mut h = FlashHost::new(&mut n, payload, SDRAM_BASE, ms(50)).unwrap();
    let hello = h.start(&mut n).unwrap();
    (n, h, hello)
}

fn ask(n: &mut Omap1Node, h: &mut FlashHost, id: u8, data: &[u8]) -> Result<Message, LoaderFault> {
    h.ask(
        n,
        &Message {
            id,
            data: data.to_vec(),
        },
    )
}

#[test]
fn a_file_goes_through_in_blocks_and_the_last_may_be_short() {
    let (mut n, mut h, hello) = started(&loader());
    assert_eq!((hello.id, hello.data), (message::VERSION, vec![0, 0]));
    assert_eq!(
        ask(&mut n, &mut h, message::STATE, &[]).unwrap().data,
        [state::STARTED, 0]
    );
    let file: Vec<u8> = (0..1000u32).map(|i| (i * 7 + i / 256) as u8).collect();
    let mut heard = Vec::new();
    h.write(&mut n, &file, 256, &mut |gone| {
        heard.push(gone);
        true
    })
    .unwrap();
    assert_eq!(heard, [256, 512, 768, 1000]);
    assert_eq!(n.fab().peek(MEDIUM, 1000).unwrap(), file);
    assert!(!h.restarted());
    assert_eq!(ask(&mut n, &mut h, message::RESTART, &[]).unwrap().data, [0, 0]);
    assert!(h.restarted());
}

/// The format's record is a file of one block, its two sums right.
#[test]
fn the_formats_record_goes_as_one_block() {
    let (mut n, mut h, _) = started(&loader());
    h.format(&mut n, 0x0280_0000, 0x0500_0000).unwrap();
    let b = n.fab().peek(MEDIUM, 48).unwrap();
    assert_eq!(b, area(0x0280_0000, 0x0500_0000));
    assert_eq!(b[..8], [0x28, 0, 0, 0, 0, 0x43, 0xF0, 1]);
    assert_eq!(b[8..16], [0, 0, 0, 0x20, 0, 0, 0, 0xAB]);
    let sum = |b: &[u8]| b.iter().fold(0u8, |s, x| s.wrapping_add(*x));
    assert_eq!((sum(&b[1..16]), b[5].wrapping_add(sum(&b[16..]))), (0xFF, 0));
}

/// A loader's file: a byte, its header's length, the header, the program.
fn loader_file() -> Vec<u8> {
    let mut f = vec![0xB2, 0, 0, 0, 3, 1, 2, 3];
    f.extend(loader());
    f
}

#[test]
fn a_loaders_program_follows_its_header() {
    let f = loader_file();
    assert_eq!(program(&f), Some(&*loader()));
    assert_eq!(program(&f[..4]), None);
    assert_eq!(program(&[0xB2, 0, 0, 0, 9, 0]), None);
}

/// A file says how its chip is divided by the same record among its own, behind others; one without it, one whose
/// division is none and one cut short say nothing.
#[test]
fn a_file_may_say_how_its_chip_is_divided() {
    let record = |partition: u8, data: &[u8]| {
        let mut r = vec![0x28, 0, 0, 0, 0, 0, partition, 1];
        r.extend(u32::try_from(data.len()).unwrap().to_be_bytes());
        r.extend([0; 4]);
        r.extend(data);
        r
    };
    let file = |records: &[Vec<u8>]| [&[0xA2, 0, 0, 0, 4, 0, 0, 0, 0][..], &records.concat()].concat();
    let other = record(2, &[0x56, 0x34, 0x12, 0x99, 0, 0, 0, 1, 0, 0, 0, 2]);
    let own = area(0x0320_0000, 0x0500_0000);
    let whole = file(&[other.clone(), own.clone(), other.clone()]);
    assert_eq!(division(&whole), Some((0x0320_0000, 0x0500_0000)));
    assert_eq!(division(&file(std::slice::from_ref(&other))), None);
    for (image, raw) in [(0, 0x0500_0000), (0x0500_0001, 0x0500_0000)] {
        assert_eq!(division(&file(&[area(image, raw)])), None);
    }
    let cut = file(&[other, own]);
    assert_eq!(division(&cut[..cut.len() - 1]), None);
    assert_eq!(division(&[]), None);
}

/// An erased chip: the format's record, then the loader afresh and the files in their order, each heard block by block.
#[test]
fn a_chip_is_laid_with_its_files_in_order() {
    let (one, two) = (vec![0x11; 0x8001], vec![0x22; 5]);
    let file = loader_file();
    let what = ChipFiles {
        loader: &file,
        area: (0x0280_0000, 0x0500_0000),
        files: &[&one, &two],
    };
    let mut n = node_of(Start::default());
    let mut heard = Vec::new();
    lay_chip(&mut n, &what, ms(500), &mut |k, gone| {
        heard.push((k, gone));
        true
    })
    .unwrap();
    assert_eq!(heard, [(0, 0x8000), (0, 0x8001), (1, 5)]);
    // the test's loader puts each file over the one before
    assert_eq!(n.fab().peek(MEDIUM, 6).unwrap(), [0x22, 0x22, 0x22, 0x22, 0x22, 0x11]);
    let mut n = node_of(Start::default());
    let ended = lay_chip(&mut n, &what, ms(500), &mut |_, _| false);
    assert_eq!(ended.unwrap_err(), LoaderFault::Ended);
    let none = ChipFiles { loader: &[], ..what };
    let none = lay_chip(&mut n, &none, ms(1), &mut |_, _| true);
    assert_eq!(none.unwrap_err(), LoaderFault::NoLoader);
}

#[test]
fn an_answers_error_is_the_writes_error() {
    let (mut n, mut h, _) = started(&loader());
    ask(&mut n, &mut h, message::BEGIN, &[0, 1, 0, 0, 0, 64, 0, 0]).unwrap();
    // Block 2 where the loader waits for block 1.
    let mut second = vec![0, 2, 0, 0, 0, 64, 0, 0, 0, 0];
    second.extend([0x55; 64]);
    let a = ask(&mut n, &mut h, message::BLOCK, &second).unwrap();
    assert_eq!(a.data, [0, 2, 0, 0, 0, 0, 1, 0, 0, 0]);
    assert_eq!(
        n.fab().peek(MEDIUM, 4).unwrap(),
        [0; 4],
        "a refused block is not written"
    );
}

/// A loader's text comes with its values in it, line by line, the last one open; an error of the loader's brings it.
#[test]
fn what_a_loader_prints_goes_with_its_error() {
    let (mut n, mut h, _) = started(&printing_loader());
    let said: Vec<&str> = h.said().collect();
    assert_eq!(said, ["-5, 0x00AB <chip> 07", "open "]);
    // nothing sent, so the loader is not done
    let none = h.write(&mut n, &[], 256, &mut |_| true).unwrap_err();
    assert_eq!(
        none,
        LoaderFault::Refused("the state at the end: [E0, 00]; it printed: -5, 0x00AB <chip> 07 | open ".into())
    );
    let (mut n, mut h, _) = started(&loader());
    assert_eq!(h.said().count(), 0);
    let none = h.write(&mut n, &[], 256, &mut |_| true).unwrap_err();
    assert_eq!(none, LoaderFault::Refused("the state at the end: [E0, 00]".into()));
}

#[test]
fn a_payload_without_entries_is_no_loader() {
    let mut n = node_of(Start::default());
    let r = FlashHost::new(&mut n, &[0; 0x100], SDRAM_BASE, ms(1));
    assert_eq!(r.unwrap_err(), LoaderFault::NoLoader);
}

#[test]
fn a_call_that_never_returns_ends_with_its_time() {
    let mut l = loader();
    let start = 0xC4;
    l[start..start + 4].copy_from_slice(&0xEAFF_FFFEu32.to_le_bytes());
    let mut n = node_of(Start::default());
    let mut h = FlashHost::new(&mut n, &l, SDRAM_BASE, ms(1)).unwrap();
    assert_eq!(
        h.start(&mut n).unwrap_err(),
        LoaderFault::Late {
            pc: SDRAM_BASE + start as u32
        }
    );
}
