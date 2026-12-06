// SPDX-License-Identifier: MPL-2.0

//! A little-endian processor's view of a DSP's memory with each 32-bit cell's halfwords exchanged: a crossed window
//! ([`Region::layout`]). The DSP's memory keeps every word master's layout (word `w` at bytes `2w`, `2w + 1`, most
//! significant first: `ngfxe_emu_bus::words`) behind the DSP's big-endian word view. The processor's window reads it as
//! big-endian 32-bit cells, each value intact with the even word in its high half (the DSP's long-word order), so its
//! halfword at `A` is DSP word `(A ^ 2) / 2`.

use ngfxe_device_bench::NoDevices;
use ngfxe_emu_bus::{
    AddError, Backing, Be32, Bus, DecodeGeometry, DevId, Le, NoObserver, Order, Region, Stores, View, kind, words,
};
use ngfxe_emu_core::{AccessAttrs, AccessCtx, AddrSpace, Ctx, MasterId, Origin, Time, ViewId, Width};

/// The DSP's memory as its own view places it: program byte `0x800000`, data word `0x400000`.
const DSP_BYTE: u32 = 0x0080_0000;
const DSP_WORD: u32 = DSP_BYTE / 2;
/// The processor's window onto it.
const WIN: u32 = 0x0C09_0000;
const SIZE: u32 = 0x1_0000;
/// The processor's own RAM, beside the window in the same view.
const RAM: u32 = 0x0C10_0000;

struct Chip {
    mcu: [View<Le>; 1],
    dsp: [View<Be32>; 1],
    stores: Stores,
    mem: Backing,
    ctx: Ctx,
    devs: NoDevices,
    obs: NoObserver,
}

fn chip() -> Chip {
    let mut stores = Stores::new();
    let mem = Backing {
        store: stores.add_zeroed("dsp-mem", SIZE as usize),
        offset: 0,
    };
    let ram = stores.add_zeroed("ram", 0x1000);
    let mut mcu = View::<Le>::with_geometry(ViewId(0), AddrSpace::Data, DecodeGeometry::DEFAULT);
    let mut dsp = View::<Be32>::with_geometry(ViewId(1), AddrSpace::Data, DecodeGeometry::DEFAULT);
    let window = Region {
        backing: Some(mem),
        layout: Some(Order::Be32),
        ..Region::new("dsp-window", WIN, SIZE, kind::RAM)
    };
    assert_eq!(mcu.add(window, &stores), Ok(0));
    mcu.add(
        Region {
            backing: Some(Backing { store: ram, offset: 0 }),
            ..Region::new("ram", RAM, 0x1000, kind::RAM)
        },
        &stores,
    )
    .unwrap();
    dsp.add(
        Region {
            backing: Some(mem),
            ..Region::new("dsp-mem", DSP_BYTE, SIZE, kind::RAM)
        },
        &stores,
    )
    .unwrap();
    Chip {
        mcu: [mcu],
        dsp: [dsp],
        stores,
        mem,
        ctx: Ctx::new("crossed-window"),
        devs: NoDevices,
        obs: NoObserver,
    }
}

impl Chip {
    fn mcu(&mut self) -> Bus<'_, NoDevices, NoObserver, Le> {
        Bus {
            views: &mut self.mcu,
            view: 0,
            stores: &mut self.stores,
            devs: &mut self.devs,
            ctx: &mut self.ctx,
            obs: &mut self.obs,
        }
    }
    fn dsp(&mut self) -> Bus<'_, NoDevices, NoObserver> {
        Bus {
            views: &mut self.dsp,
            view: 0,
            stores: &mut self.stores,
            devs: &mut self.devs,
            ctx: &mut self.ctx,
            obs: &mut self.obs,
        }
    }
    fn mem(&self, off: usize, n: usize) -> &[u8] {
        &self.stores.bytes(self.mem.store)[off..off + n]
    }
}

fn master(id: u8) -> AccessCtx {
    AccessCtx {
        master: MasterId(id),
        origin: Origin { pc: 0, lr: 0, mode: 0 },
        attrs: AccessAttrs::CPU,
        time: Time(0),
    }
}

#[test]
fn the_dsp_s_words_through_the_window_each_cell_s_halves_exchanged() {
    let mut c = chip();
    let (m, d) = (master(0), master(2));
    // the DSP writes its words 0 and 1 (its long word 0x12345678, high word first)
    c.dsp().write_word(&d, DSP_WORD, 0x1234);
    c.dsp().write_word(&d, DSP_WORD + 1, 0x5678);
    assert_eq!(
        c.mem(0, 4),
        &[0x12, 0x34, 0x56, 0x78],
        "the DSP's layout: its words big-endian"
    );
    // the processor's halfword at +0 is the cell's low half: word 1; at +2 its high half: word 0
    assert_eq!(c.mcu().read16(&m, WIN), 0x5678);
    assert_eq!(c.mcu().read16(&m, WIN + 2), 0x1234);
    // its word is the cell's value: the DSP's long word, intact
    assert_eq!(c.mcu().read32(&m, WIN), 0x1234_5678);
    // its bytes: the low byte of word 1 first
    let bytes: Vec<u8> = (0..4).map(|k| c.mcu().read8(&m, WIN + k)).collect();
    assert_eq!(bytes, [0x78, 0x56, 0x34, 0x12]);
    assert_eq!(
        c.mcu().read16(&m, WIN + 1),
        0x5678,
        "an unaligned halfword reads the aligned one"
    );
    // the processor writes: its word lands as two DSP words, high first; a halfword at +2 as word 2k
    c.mcu().write32(&m, WIN + 8, 0xAABB_CCDD);
    c.mcu().write16(&m, WIN + 0x0E, 0x0E0E);
    assert_eq!(
        (c.dsp().read_word(&d, DSP_WORD + 4), c.dsp().read_word(&d, DSP_WORD + 5)),
        (0xAABB, 0xCCDD)
    );
    assert_eq!(c.dsp().read_word(&d, DSP_WORD + 6), 0x0E0E, "(0x0E ^ 2) / 2 = word 6");
    // a byte at +0x10, the low byte of the halfword at +0x10 — DSP word 9's low byte
    c.mcu().write8(&m, WIN + 0x10, 0x5A);
    c.mcu().write8(&m, WIN + 0x11, 0xA5);
    assert_eq!(c.dsp().read_word(&d, DSP_WORD + 9), 0xA55A);
    assert_eq!(
        c.mem(0x12, 2),
        &[0xA5, 0x5A],
        "word 9 at bytes 0x12, 0x13, most significant first"
    );
    // the counters are each view's own
    let (mc, dc) = (*c.mcu[0].counters(), *c.dsp[0].counters());
    assert_eq!((mc.n_reads, mc.n_writes, mc.n_unmapped), (8, 4, 0));
    assert_eq!((dc.n_reads, dc.n_writes, dc.n_unmapped), (4, 2, 0));
}

/// The boot copy: the processor moves 16-bit units (the DSP's words in the image's order) through the window, each
/// stored two bytes from a plain copy's place (`2k ^ 2`); the DSP reads them as its words in order.
#[test]
fn a_copy_two_bytes_away_lands_as_the_dsp_s_words_in_order() {
    let mut c = chip();
    let (m, d) = (master(0), master(2));
    let units: Vec<u16> = (0..64u16).map(|k| 0x1000 + k * 0x0101).collect();
    for (k, &u) in units.iter().enumerate() {
        c.mcu().write16(&m, WIN + 0x100 + ((2 * k as u32) ^ 2), u);
    }
    for (k, &u) in units.iter().enumerate() {
        assert_eq!(c.dsp().read_word(&d, DSP_WORD + 0x80 + k as u32), u, "word {k}");
    }
    // the DSP's program bytes: each word's high byte first, in order
    let mut prog = [0u8; 8];
    assert!(c.dsp().peek(DSP_BYTE + 0x100, &mut prog));
    assert_eq!(prog, [0x10, 0x00, 0x11, 0x01, 0x12, 0x02, 0x13, 0x03]);
    // the processor's peek is its own bytes' view: the cell's other end
    let mut seen = [0u8; 4];
    assert!(c.mcu().peek(WIN + 0x100, &mut seen));
    let read: Vec<u8> = (0..4).map(|k| c.mcu().read8(&m, WIN + 0x100 + k)).collect();
    assert_eq!(seen.to_vec(), read);
    assert_eq!(seen, [0x01, 0x11, 0x00, 0x10]);
    // a plain copy (each unit at `2k`) would have swapped every pair of words
    assert_eq!(words::byte_of(1) ^ 2, 0, "word 1 is the processor's halfword at +0");
}

/// The plain and span paths leave a crossed window to the full path; a region of the view's own order beside it is
/// plain.
#[test]
fn the_window_is_the_full_path_s() {
    let mut c = chip();
    let m = master(0);
    c.stores.bytes_mut(c.mem.store)[..4].copy_from_slice(&[0x12, 0x34, 0x56, 0x78]);
    let v = &mut c.mcu[0];
    for w in [Width::W8, Width::W16, Width::W32] {
        assert_eq!(v.read_plain(&c.stores, WIN, w), None, "{w:?}");
    }
    assert!(!v.write_plain(&mut c.stores, WIN, Width::W16, 1));
    let mut span = [0u8; 4];
    assert!(!v.read_plain_span(&c.stores, WIN, &mut span));
    assert_eq!(v.counters().n_reads + v.counters().n_writes, 0, "nothing counted");
    assert_eq!(
        &c.stores.bytes(c.mem.store)[..4],
        &[0x12, 0x34, 0x56, 0x78],
        "nothing written"
    );
    // the processor's own RAM in the same view: plain, little-endian
    assert!(v.write_plain(&mut c.stores, RAM, Width::W32, 0x0102_0304));
    assert_eq!(v.read_plain(&c.stores, RAM + 2, Width::W16), Some(0x0102));
    // the fetch: the window holds no code
    assert_eq!(v.fetch_region(WIN), None);
    assert_eq!(c.mcu().read32(&m, RAM), 0x0102_0304);
}

#[test]
fn a_window_a_view_cannot_read_across_is_refused() {
    let mut stores = Stores::new();
    let mem = Backing {
        store: stores.add_zeroed("dsp-mem", SIZE as usize),
        offset: 0,
    };
    let window = Region {
        backing: Some(mem),
        layout: Some(Order::Le),
        ..Region::new("w", WIN, SIZE, kind::RAM)
    };
    // a big-endian view crosses nothing
    let mut be = View::new(ViewId(0));
    assert_eq!(be.add(window, &stores), Err(AddError::Layout));
    assert_eq!(
        be.add(
            Region {
                layout: Some(Order::Be32),
                ..window
            },
            &stores
        ),
        Ok(0),
        "its own order is no crossing"
    );
    let crossing = Region {
        layout: Some(Order::Be32),
        ..window
    };
    let le = || View::<Le>::with_geometry(ViewId(0), AddrSpace::Data, DecodeGeometry::DEFAULT);
    for (bad, why) in [
        (
            Region {
                exec_ok: true,
                ..crossing
            },
            "executable",
        ),
        (
            Region {
                alias_delta: 0x1_0000,
                ..crossing
            },
            "an alias",
        ),
        (
            Region {
                dev: Some(DevId(0)),
                ..crossing
            },
            "a device's",
        ),
        (
            Region {
                kind: kind::MMIO,
                dev: Some(DevId(0)),
                ..crossing
            },
            "a device's registers",
        ),
        (
            Region {
                base: WIN + 2,
                size: SIZE - 4,
                ..crossing
            },
            "its base inside a cell",
        ),
        (
            Region {
                size: SIZE - 2,
                ..crossing
            },
            "its size not whole cells",
        ),
        (
            Region {
                size: SIZE - 4,
                backing: Some(Backing { offset: 2, ..mem }),
                ..crossing
            },
            "its backing inside a cell",
        ),
    ] {
        assert_eq!(le().add(bad, &stores), Err(AddError::Layout), "{why}");
    }
    assert_eq!(le().add(crossing, &stores), Ok(0));
    assert_eq!(AddError::Layout.code(), ngfxe_emu_core::ResultCode::ErrInval);
}
