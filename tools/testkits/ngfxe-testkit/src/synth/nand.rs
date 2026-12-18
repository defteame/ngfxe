// SPDX-License-Identifier: MPL-2.0

//! The 6230's NAND, synthesised: blocks of 16 pages of 512 bytes and 16 spare ones, the first page a unit's header, the others
//! its sectors (`ngfxe-fmt-cnt`'s `nand` has the layout). Validated by: the same reader lists the 6230's own volume as the phone
//! does.

/// A page's bytes, its spare ones too.
pub const PAGE: usize = 512 + 16;
/// A block's pages.
pub const PAGES: usize = 16;
/// A block's bytes.
pub const BLOCK: usize = PAGES * PAGE;

/// The state of a page that is being written.
pub const WRITING: u8 = 0xFF;
/// The same, live.
pub const LIVE: u8 = 0xFE;
/// The same, given up.
pub const GIVEN_UP: u8 = 0x00;

/// A page to write.
#[derive(Clone, Debug)]
pub struct PageSpec {
    /// Its state.
    pub state: u8,
    /// Its sector's number.
    pub sector: u32,
    /// The sector's bytes, at most 512.
    pub data: Vec<u8>,
}

impl PageSpec {
    /// A live copy of `sector`.
    #[must_use]
    pub fn live(sector: u32, data: &[u8]) -> PageSpec {
        PageSpec {
            state: LIVE,
            sector,
            data: data.to_vec(),
        }
    }
}

/// `page` with `data`, and in its spare bytes `number` and `state`.
fn lay(page: &mut [u8], data: &[u8], number: u32, state: u8) {
    page[..data.len()].copy_from_slice(data);
    page[512..515].copy_from_slice(&number.to_le_bytes()[..3]);
    page[515] = state;
}

/// The block of the unit `number`, of `age`, its header in `state`, with `pages`.
///
/// # Panics
/// For more pages than a unit has.
#[must_use]
pub fn unit(number: u32, age: u32, state: u8, pages: &[PageSpec]) -> Vec<u8> {
    assert!(pages.len() < PAGES, "a unit has {} pages", PAGES - 1);
    let mut b = vec![0xFF; BLOCK];
    let mut head = b"SSR200\0\0".to_vec();
    for n in [0, 0, 0, 2, number] {
        head.extend(n.to_le_bytes());
    }
    lay(&mut b[..PAGE], &head, age, state);
    for (p, to) in pages.iter().zip(b.chunks_exact_mut(PAGE).skip(1)) {
        lay(to, &p.data, p.sector, p.state);
    }
    b
}

/// A NAND of `units` units with `volume` in it: block 0 erased, each unit, and the free block after them.
///
/// # Panics
/// For a volume of more sectors than the units hold.
#[must_use]
pub fn store(volume: &[u8], units: u32) -> Vec<u8> {
    let mut held: Vec<Vec<PageSpec>> = vec![Vec::new(); units as usize];
    for (data, sector) in volume.chunks(512).zip(0u32..) {
        // a sector that was never written reads as this
        if data.iter().any(|b| *b != 0xFF) {
            held[(sector % units) as usize].push(PageSpec::live(sector, data));
        }
    }
    let mut out = vec![0xFF; BLOCK];
    for (pages, number) in held.iter().zip(0u32..) {
        out.extend(unit(number, 1, LIVE, pages));
    }
    out.extend(vec![0xFF; BLOCK]);
    out
}
