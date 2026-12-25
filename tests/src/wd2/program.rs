// SPDX-License-Identifier: MPL-2.0

//! A Symbian program made in code, and a memory card that holds it, for what no program in the WD2 phones' ROMs does:
//! [`colours`] draws the same four ramps in 4,096 and in 65,536 colours by turns, the whole display its own. It runs on
//! the 7610 and the 6600 alike, straight from the card.
//!
//! The program is ARM code written out in [`colours`], bound to the phone's libraries by ordinal, in the image format of
//! Symbian 7.0s \[R: `f32image.h`; the fields as `petran` 1.00 writes them\]. It is an application by its name and its
//! numbers alone: the menu starts it, its library's one export draws, and it never comes back to the menu's framework.

use ngfxe_testkit::synth::fat::{FatFile, FatSpec, volume};

/// The columns of a level and the rows of a ramp: sixteen levels and four ramps fill the display.
pub const LEVEL: (u16, u16) = (11, 52);
/// How long each picture stands, in microseconds.
pub const STANDS_US: u32 = 4_000_000;

/// `TDisplayMode`'s 4,096 and 65,536 colours \[R: `gdi.h`\].
const EARLY: u32 = 10;
/// See [`EARLY`].
const FULL: u32 = 7;

/// The libraries' calls the program makes, by ordinal \[R: the SDK's import libraries\].
const EUSER: &[(&str, u32)] = &[("User::After", 21), ("CBase::operator new", 1582)];
/// The window server's client library's.
const WS32: &[(&str, u32)] = &[
    ("CWindowGc::Activate", 3),
    ("RWindow::BeginRedraw", 10),
    ("CWindowGc::Clear", 33),
    ("RWsSession::Connect", 43),
    ("RWindowGroup::Construct", 45),
    ("CWsScreenDevice::Construct", 47),
    ("RWindow::Construct", 51),
    ("CWsScreenDevice::CreateContext", 57),
    ("CWindowGc::Deactivate", 59),
    ("RWindow::EndRedraw", 103),
    ("RWsSession::Flush", 109),
    ("RWindow::Invalidate", 142),
    ("CWindowGc::SetBrushColor", 192),
    ("CWindowGc::SetBrushStyle", 194),
    ("RWindow::SetExtent", 206),
    ("RWindowBase::SetRequiredDisplayMode", 225),
    ("RWindowBase::SetVisible", 238),
    ("RWsSession::RWsSession", 268),
    ("RWindowGroup::RWindowGroup", 272),
    ("CWsScreenDevice::CWsScreenDevice", 276),
    ("RWindow::RWindow", 284),
    ("RWindowBase::Activate", 291),
];
/// The libraries as the image names them.
const LIBRARIES: [(&str, &[(&str, u32)]); 2] = [("EUSER[100039e5].DLL", EUSER), ("WS32[10003b21].DLL", WS32)];

/// ARM code as it grows: a word an instruction, the calls bound once the code is whole.
#[derive(Default)]
struct Code {
    words: Vec<u32>,
    calls: Vec<(usize, &'static str)>,
}

impl Code {
    /// Always.
    const AL: u32 = 0xE000_0000;

    fn put(&mut self, word: u32) {
        self.words.push(word);
    }

    /// `MOV rd, #imm`, below 256.
    fn set(&mut self, rd: u32, imm: u32) {
        assert!(imm < 256);
        self.put(Self::AL | 0x03A0_0000 | rd << 12 | imm);
    }

    /// `MOV rd, rm`.
    fn copy(&mut self, rd: u32, rm: u32) {
        self.put(Self::AL | 0x01A0_0000 | rd << 12 | rm);
    }

    /// `ADD rd, rn, #imm`, below 256.
    fn add(&mut self, rd: u32, rn: u32, imm: u32) {
        assert!(imm < 256);
        self.put(Self::AL | 0x0280_0000 | rn << 16 | rd << 12 | imm);
    }

    /// `STR rd, [rn, #at]`.
    fn store(&mut self, rd: u32, rn: u32, at: u32) {
        assert!(at < 4096);
        self.put(Self::AL | 0x0580_0000 | rn << 16 | rd << 12 | at);
    }

    /// `LDR rd, [rn, #at]`.
    fn load(&mut self, rd: u32, rn: u32, at: u32) {
        assert!(at < 4096);
        self.put(Self::AL | 0x0590_0000 | rn << 16 | rd << 12 | at);
    }

    /// `CMP rn, #imm`, then `BNE to`.
    fn until(&mut self, rn: u32, imm: u32, to: usize) {
        assert!(imm < 256);
        self.put(Self::AL | 0x0350_0000 | rn << 16 | imm);
        let b = branch(self.words.len(), to);
        self.put(0x1A00_0000 | b);
    }

    /// A call of a library's function.
    fn call(&mut self, name: &'static str) {
        self.calls.push((self.words.len(), name));
        self.put(Self::AL | 0x0B00_0000);
    }
}

/// A branch's offset field, from the word `at` to the word `to`.
fn branch(at: usize, to: usize) -> u32 {
    (to as u32).wrapping_sub(at as u32).wrapping_sub(2) & 0x00FF_FFFF
}

/// The program's code: the library's entry point first, which answers 0, then its one export. The places in the export's
/// frame are `R4`'s; a call takes its arguments in `R0` to `R3`.
fn code() -> (Code, usize) {
    /// The frame: the session, the window group, the window, the context's address, a colour, a rectangle, a place, a size.
    const SESSION: u32 = 0;
    const GROUP: u32 = 0x20;
    const WINDOW: u32 = 0x40;
    const CONTEXT: u32 = 0x80;
    const COLOUR: u32 = 0x84;
    const RECT: u32 = 0x88;
    const PLACE: u32 = 0x98;
    const SIZE: u32 = 0xA0;
    const FRAME: u32 = 0xB0;
    let mut c = Code::default();
    c.set(0, 0);
    c.put(0xE12F_FF1E); // BX LR
    let export = c.words.len();
    c.put(0xE92D_4FF0); // PUSH {R4-R11, LR}
    c.put(0xE24D_D000 | FRAME); // SUB SP, SP, #FRAME
    c.copy(4, 13);
    c.add(0, 4, SESSION);
    c.call("RWsSession::RWsSession");
    c.add(0, 4, SESSION);
    c.call("RWsSession::Connect");
    // the screen's device in R5, its context in R7
    c.set(0, 0x80);
    c.call("CBase::operator new");
    c.copy(5, 0);
    c.add(1, 4, SESSION);
    c.call("CWsScreenDevice::CWsScreenDevice");
    c.copy(0, 5);
    c.call("CWsScreenDevice::Construct");
    c.copy(0, 5);
    c.add(1, 4, CONTEXT);
    c.call("CWsScreenDevice::CreateContext");
    c.load(7, 4, CONTEXT);
    // a window of the whole display in a group of its own, in front of the menu's
    c.add(0, 4, GROUP);
    c.add(1, 4, SESSION);
    c.call("RWindowGroup::RWindowGroup");
    c.add(0, 4, GROUP);
    c.set(1, 1);
    c.call("RWindowGroup::Construct");
    c.add(0, 4, WINDOW);
    c.add(1, 4, SESSION);
    c.call("RWindow::RWindow");
    c.add(0, 4, WINDOW);
    c.add(1, 4, GROUP);
    c.set(2, 2);
    c.call("RWindow::Construct");
    c.set(0, 0);
    c.store(0, 4, PLACE);
    c.store(0, 4, PLACE + 4);
    c.set(0, u32::from(super::SCREEN.0));
    c.store(0, 4, SIZE);
    c.set(0, u32::from(super::SCREEN.1));
    c.store(0, 4, SIZE + 4);
    c.add(0, 4, WINDOW);
    c.add(1, 4, PLACE);
    c.add(2, 4, SIZE);
    c.call("RWindow::SetExtent");
    c.add(0, 4, WINDOW);
    c.call("RWindowBase::Activate");
    c.set(6, EARLY);

    // a picture in the colours R6 names, the window away while they change: the window server takes the display to fewer
    // colours only when a window comes or goes \[C:run\]
    let picture = c.words.len();
    c.add(0, 4, WINDOW);
    c.set(1, 0);
    c.call("RWindowBase::SetVisible");
    c.add(0, 4, WINDOW);
    c.copy(1, 6);
    c.call("RWindowBase::SetRequiredDisplayMode");
    c.add(0, 4, WINDOW);
    c.set(1, 1);
    c.call("RWindowBase::SetVisible");
    c.add(0, 4, WINDOW);
    c.call("RWindow::Invalidate");
    c.add(0, 4, WINDOW);
    c.call("RWindow::BeginRedraw");
    c.copy(0, 7);
    c.add(1, 4, WINDOW);
    c.call("CWindowGc::Activate");
    c.copy(0, 7);
    c.set(1, 1);
    c.call("CWindowGc::SetBrushStyle");
    // R8 the ramp's first row; R10 what its levels are multiplied by: red, green, blue, all three
    c.set(8, 0);
    c.set(10, 0x11);
    let ramp = c.words.len();
    // R9 the level's first column; R11 its colour
    c.set(9, 0);
    c.set(11, 0);
    let level = c.words.len();
    c.store(11, 4, COLOUR);
    c.store(9, 4, RECT);
    c.store(8, 4, RECT + 4);
    c.add(9, 9, u32::from(LEVEL.0));
    c.store(9, 4, RECT + 8);
    c.add(0, 8, u32::from(LEVEL.1));
    c.store(0, 4, RECT + 12);
    c.put(0xE08B_B00A); // ADD R11, R11, R10
    c.copy(0, 7);
    c.add(1, 4, COLOUR);
    c.call("CWindowGc::SetBrushColor");
    c.copy(0, 7);
    c.add(1, 4, RECT);
    c.call("CWindowGc::Clear");
    c.until(9, 16 * u32::from(LEVEL.0), level);
    c.add(8, 8, u32::from(LEVEL.1));
    // the fourth ramp's multiplier is the first three's together
    c.put(0xE1A0_A40A); // MOV R10, R10, LSL #8
    c.put(0xE358_0000 | (3 * u32::from(LEVEL.1))); // CMP R8, #the fourth ramp's row
    c.put(0x03A0_A011); // MOVEQ R10, #0x11
    c.put(0x038A_AC11); // ORREQ R10, R10, #0x1100
    c.put(0x038A_A811); // ORREQ R10, R10, #0x110000
    c.until(8, 4 * u32::from(LEVEL.1), ramp);
    c.copy(0, 7);
    c.call("CWindowGc::Deactivate");
    c.add(0, 4, WINDOW);
    c.call("RWindow::EndRedraw");
    c.add(0, 4, SESSION);
    c.call("RWsSession::Flush");
    c.put(0xE59F_0008); // LDR R0, [PC, #8]
    c.call("User::After");
    c.put(0xE226_6000 | (EARLY ^ FULL)); // EOR R6, R6, #the other mode
    let b = branch(c.words.len(), picture);
    c.put(Code::AL | 0x0A00_0000 | b);
    c.put(STANDS_US);
    (c, export)
}

/// CRC-16 with the polynomial `0x1021`, from 0, of every other byte of `b` from `from` on.
fn crc(b: &[u8], from: usize) -> u32 {
    b.iter().skip(from).step_by(2).fold(0, |c, &v| {
        (0..8).fold(c ^ u32::from(v) << 8, |c, _| {
            (c << 1 ^ if c & 0x8000 == 0 { 0 } else { 0x1021 }) & 0xFFFF
        })
    })
}

/// The program's image, `Colours.app`.
///
/// # Panics
///
/// A call in its code names no library's function.
#[must_use]
pub fn colours() -> Vec<u8> {
    const HEADER: usize = 0x7C;
    /// An application's three numbers, the third its own, out of the range for tries \[R: the SDK\].
    const UIDS: [u32; 3] = [0x1000_0079, 0x1000_39CE, 0x0F00_4096];
    let (mut c, export) = code();
    let functions: Vec<(&str, u32)> = LIBRARIES.iter().flat_map(|(_, f)| f.iter().copied()).collect();
    // a call goes over a step of two words that loads the function's address from the table behind the code
    let steps = c.words.len();
    let table = steps + 2 * functions.len();
    for k in 0..functions.len() {
        let at = steps + 2 * k;
        c.put(0xE59F_C000 | (4 * (table + k - at - 2) as u32)); // LDR R12, [PC, #to the table]
        c.put(0xE12F_FF1C); // BX R12
    }
    for (at, name) in std::mem::take(&mut c.calls) {
        let k = functions
            .iter()
            .position(|f| f.0 == name)
            .expect("a library's function");
        c.words[at] |= branch(at, steps + 2 * k);
    }
    // the table as the loader finds it, ordinals; then the list of exports, the one's offset in the code
    c.words.extend(functions.iter().map(|f| f.1));
    let exports = c.words.len();
    c.put(4 * export as u32);
    let sum = c.words.iter().fold(0u32, |s, &w| s.wrapping_add(w));

    // the imports: each library's name, its functions' count and ordinals
    let blocks: usize = LIBRARIES.iter().map(|(_, f)| 8 + 4 * f.len()).sum();
    let (mut imports, mut names) = (vec![0u8; 4], Vec::new());
    for (name, f) in LIBRARIES {
        let at = 4 + blocks + names.len();
        imports.extend([at as u32, f.len() as u32].map(u32::to_le_bytes).as_flattened());
        f.iter().for_each(|f| imports.extend(f.1.to_le_bytes()));
        names.extend(name.bytes().chain([0]));
    }
    names.resize(names.len().next_multiple_of(4), 0);
    imports.append(&mut names);
    let len = imports.len() as u32;
    imports[..4].copy_from_slice(&len.to_le_bytes());

    let uids: Vec<u8> = UIDS.iter().flat_map(|u| u.to_le_bytes()).collect();
    let size = 4 * c.words.len();
    let header: [u32; HEADER / 4] = [
        UIDS[0],
        UIDS[1],
        UIDS[2],
        crc(&uids, 1) << 16 | crc(&uids, 0),
        u32::from_le_bytes(*b"EPOC"),
        0x2000, // the processor: ARM
        sum,
        0, // no data's sum
        0x00BB_0001,
        0,
        0x00E3_0000, // the time
        0x0100_0003, // a library whose entry point is not called
        size as u32,
        0,
        0x1000, // the heap, least and most
        0x10_0000,
        0x2000, // the stack
        0,
        0, // the entry point
        0x1000_0000,
        0,
        LIBRARIES.len() as u32,
        (HEADER + 4 * exports) as u32,
        1,
        4 * table as u32,
        HEADER as u32,
        0,
        (HEADER + size) as u32,
        0, // nothing to move in the code or the data
        0,
        350, // the priority: foreground
    ];
    let words = header.iter().chain(&c.words);
    words.flat_map(|w| w.to_le_bytes()).chain(imports).collect()
}

/// A card of 32 MB with [`colours`] on it, where a program lies: one partition with a FAT16 volume, as a phone formats it.
#[must_use]
pub fn card() -> Vec<u8> {
    /// The partition's first sector, and the card's sectors.
    const START: usize = 32;
    const SECTORS: usize = 62_720;
    let mut v = volume(&FatSpec {
        sectors: SECTORS - START,
        per_cluster: 2,
        files: vec![FatFile::new("System/Apps/Colours/Colours.app", &colours())],
        scattered: false,
    });
    // the disk's shape and the extended fields, which the phone's file server reads
    v[24..28].copy_from_slice(&[32, 0, 16, 0]);
    v[28..32].copy_from_slice(&(START as u32).to_le_bytes());
    v[36..39].copy_from_slice(&[0x80, 0, 0x29]);
    v[54..62].copy_from_slice(b"FAT16   ");
    let mut raw = vec![0u8; START * 512];
    let entry = &mut raw[446..462];
    entry[4] = 4; // FAT16 under 32 MB
    entry[8..12].copy_from_slice(&(START as u32).to_le_bytes());
    entry[12..16].copy_from_slice(&((SECTORS - START) as u32).to_le_bytes());
    raw[510..512].copy_from_slice(&[0x55, 0xAA]);
    raw.extend(v);
    raw
}
