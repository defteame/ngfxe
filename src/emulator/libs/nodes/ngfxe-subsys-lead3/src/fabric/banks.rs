// SPDX-License-Identifier: MPL-2.0

//! The MCU's windows onto the banks it shares with a DSP, and the MCU and DMA half of the ownership monitor. A window
//! is a node device over the stores the banks live in, so a bank's bytes have one home.
//!
//! Two windows: the big banks inside the PDRAM (2, 7 and 8 at `0x000C0000–0x000FFFFF`) and the small banks (3–6 at
//! `0x007F8000–0x007FFFFF`, the boot window at the top). Each is an MMIO region of the MCU's view backed by the banks'
//! bytes, which fetches and peeks read; loads and stores come here, big-endian at the aligned address, as from RAM.
//!
//! Bank 8 moves \[D\]: while banks 2 and 7 are both the DSP's, `hw_mdi`'s bank function returns bank 8's MCU window at
//! bank 2's (`0x000C0100`, not `0x000F0100`), and the MIDI player writes its song there for the DSP to read from bank
//! 8, DSP word `w` at `0x000C0120 + (w − 0x90) × 2` \[C\]. Bank 2 holds the DSP's relocated vector table at `0x420100`
//! (MCU `0x000C0100`) and its largest code section, so the silicon must show bank 8 there \[D\]. So while
//! `DSP_DMIfCtrlR2` gives banks 2 and 7 to the DSP, the first 64 KiB of bank 2's MCU window show bank 8's bytes
//! ([`DspBankMove`]); the rest of that window, and bank 8's own, are \[U\] (modelled as each bank's own bytes). A fetch
//! or peek there reads bank 2's bytes \[S\]: the MCU runs no code in its song.
//!
//! Ownership: a load or store by the MCU or BRAIN's DMA into a bank the DSP holds (`DSP_DMIfCtrlR2`) is counted per
//! bank and master, the first few announced, never refused. A store marks its bytes dirty ([`Stores::mark_dirty`]) so
//! the node drops stale code there for the DSP and the ARM (`crate::code`).

use alloc::vec::Vec;
use core::marker::PhantomData;

use ngfxe_emu_bus::Stores;
use ngfxe_emu_core::{Access, Effects, MasterId, StoreId, Stream};

use super::{ANNOUNCE, BankExt, DspBankMove};

/// Names a node's bus masters in the fabric's reports; the DMA's foreign accesses are counted apart.
pub trait Masters {
    /// The MCU's DMA.
    const DMA: MasterId;
    /// A master's name (`"?"` for an unknown one).
    fn name(m: MasterId) -> &'static str;
}

/// A bank move in the big banks' window: the moving bank's store offset and size, the window offset it shows at, the
/// bank, and the banks the DSP must hold.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
struct Moved {
    at: u32,
    bytes: u32,
    show: u32,
    bank: u8,
    holds: Vec<u8>,
}

/// An MCU window onto a run of banks.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Window {
    /// Its first MCU byte.
    pub base: u32,
    /// Its size in bytes.
    pub size: u32,
    /// The store the banks live in.
    pub store: StoreId,
    /// Its offset in the store.
    pub offset: u32,
    /// The banks in it, by MCU address.
    pub banks: Vec<BankExt>,
}

impl Window {
    /// The bank holding window offset `o`.
    fn bank_at(&self, o: u32) -> Option<&BankExt> {
        let a = self.base.wrapping_add(o);
        self.banks.iter().find(|b| a.wrapping_sub(b.mcu) < b.bytes)
    }
}

/// Accesses to a bank by a master that does not hold it.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
pub struct ForeignMcu {
    /// The MCU's loads.
    pub mcu_reads: u64,
    /// The MCU's stores.
    pub mcu_writes: u64,
    /// The MCU's DMA, both ways.
    pub dma: u64,
}

/// The MCU's windows onto the shared banks, naming the node's masters through `M`.
#[derive(Clone, Debug)]
pub struct BankWindows<M: Masters> {
    /// The big banks' window (index 0) and the small banks' (index 1).
    pub windows: [Window; 2],
    /// The moves the big banks' window serves (`Lead3MegacellFacts::bank_moves` whose banks both lie in it).
    moved: Vec<Moved>,
    /// Accesses to banks the DSP held, by bank number.
    pub foreign: [ForeignMcu; 16],
    /// Foreign accesses announced so far.
    pub announced: u32,
    /// Loads and stores through the windows, but the MCU's own of a big bank it holds: those are of its memory
    /// ([`BankWindows::held`]), whichever way they went.
    pub n_access: u64,
    /// Accesses that hit a moved bank.
    pub n_moved: u64,
    /// The node's masters.
    masters: PhantomData<M>,
}

impl<M: Masters> BankWindows<M> {
    /// The windows `big` (over the PDRAM's banks) and `small`, with those bank `moves` whose two banks lie in the big
    /// window, the moving bank no larger than the one it shows at.
    #[must_use]
    pub fn new(big: Window, small: Window, moves: &[DspBankMove]) -> BankWindows<M> {
        let moved = moves
            .iter()
            .filter_map(|m| {
                let b = big.banks.iter().find(|b| b.number == m.bank)?;
                let t = big.banks.iter().find(|b| b.number == m.to)?;
                (b.bytes <= t.bytes).then(|| Moved {
                    at: big.offset + (b.mcu - big.base),
                    bytes: b.bytes,
                    show: t.mcu - big.base,
                    bank: m.bank,
                    holds: m.while_dsp_holds.clone(),
                })
            })
            .collect();
        BankWindows {
            windows: [big, small],
            moved,
            foreign: [ForeignMcu::default(); 16],
            announced: 0,
            n_access: 0,
            n_moved: 0,
            masters: PhantomData,
        }
    }

    /// Where offset `o` of window `w` lives, and in which bank: in the moved bank while the DSP holds (by `owns`) the
    /// banks the move names, else in the window's own.
    fn resolve(&self, w: usize, o: u32, owns: &impl Fn(u8) -> bool) -> Option<(StoreId, u32, u8, bool)> {
        let win = self.windows.get(w)?;
        if w == 0
            && let Some(m) = self
                .moved
                .iter()
                .find(|m| o.wrapping_sub(m.show) < m.bytes && m.holds.iter().all(|&b| owns(b)))
        {
            return Some((win.store, m.at + (o - m.show), m.bank, true));
        }
        let bank = win.bank_at(o)?.number;
        Some((win.store, win.offset + o, bank, false))
    }

    /// Where MCU address `a` lives when it lies in a big bank the MCU holds (`owns` as for [`BankWindows::access`]) and
    /// no moved bank shows there: the MCU's own memory then, its store and its offset in it.
    #[must_use]
    pub fn held(&self, a: u32, owns: &impl Fn(u8) -> bool) -> Option<(StoreId, u32)> {
        let w = &self.windows[0];
        let o = a.wrapping_sub(w.base);
        if o >= w.size {
            return None;
        }
        let (store, off, bank, moved) = self.resolve(0, o, owns)?;
        (!moved && !owns(bank)).then_some((store, off))
    }

    /// One access through window `w` (0 big, 1 small); `value` is `None` for a load. `owns` says whether the DSP holds
    /// a bank (`DSP_DMIfCtrlR2` on the UPP).
    pub fn access(
        &mut self,
        w: usize,
        a: &Access,
        value: Option<u32>,
        stores: &mut Stores,
        fx: &mut Effects,
        owns: &impl Fn(u8) -> bool,
    ) -> u32 {
        let n = u32::from(a.width.bytes());
        let o = a.off & !(n - 1);
        let Some((store, off, bank, moved)) = self.resolve(w, o, owns) else {
            return 0;
        };
        let dsps = owns(bank);
        if w != 0 || moved || dsps || a.master != MasterId::MCU {
            self.n_access += 1;
        }
        if moved {
            self.n_moved += 1;
        }
        if dsps && a.master != MasterId::HARNESS {
            let mcu = self.windows[w].base.wrapping_add(o);
            self.foreign_access(fx, bank, value.is_some(), a, mcu);
        }
        let at = off as usize;
        let len = n as usize;
        match value {
            None => stores
                .bytes(store)
                .get(at..at + len)
                .map_or(0, |b| b.iter().fold(0u32, |v, &x| (v << 8) | u32::from(x))),
            Some(v) => {
                let be = v.to_be_bytes();
                if let Some(dst) = stores.bytes_mut(store).get_mut(at..at + len) {
                    dst.copy_from_slice(&be[4 - len..]);
                    stores.mark_dirty(store, off, n);
                }
                0
            }
        }
    }

    /// A load through window `w` with no side effect, moves applied (`owns` as for [`BankWindows::access`]).
    #[must_use]
    pub fn peek(
        &self,
        w: usize,
        off: u32,
        width: ngfxe_emu_core::Width,
        stores: &Stores,
        owns: &impl Fn(u8) -> bool,
    ) -> Option<u32> {
        let n = u32::from(width.bytes());
        let (store, at, _, _) = self.resolve(w, off & !(n - 1), owns)?;
        let at = at as usize;
        stores
            .bytes(store)
            .get(at..at + n as usize)
            .map(|b| b.iter().fold(0u32, |v, &x| (v << 8) | u32::from(x)))
    }

    fn foreign_access(&mut self, fx: &mut Effects, bank: u8, write: bool, a: &Access, mcu: u32) {
        let f = &mut self.foreign[usize::from(bank & 15)];
        match (a.master == M::DMA, write) {
            (true, _) => f.dma += 1,
            (false, true) => f.mcu_writes += 1,
            (false, false) => f.mcu_reads += 1,
        }
        if self.announced < ANNOUNCE {
            self.announced += 1;
            fx.print(
                Stream::Stderr,
                format_args!(
                    "BANK     bank {bank} {} by {} at pc=0x{:08X}, MCU 0x{mcu:08X}: the DSP holds it (DSP_DMIfCtrlR2); \
                     reported, not enforced",
                    if write { "written" } else { "read" },
                    M::name(a.master),
                    a.origin.pc,
                ),
            );
        }
    }

    /// Writes the MCU's half of the ownership report.
    ///
    /// # Errors
    ///
    /// The writer's.
    pub fn report(&self, f: &mut dyn core::fmt::Write) -> core::fmt::Result {
        write!(
            f,
            "mcu-banks {} access(es) through the windows, {} at the moved bank's window",
            self.n_access, self.n_moved
        )?;
        let mut any = false;
        for (n, x) in self.foreign.iter().enumerate() {
            if x.mcu_reads + x.mcu_writes + x.dma != 0 {
                if !any {
                    f.write_str("; in banks the DSP held:")?;
                    any = true;
                }
                write!(f, " {n}: mcu r={} w={} dma={}", x.mcu_reads, x.mcu_writes, x.dma)?;
            }
        }
        writeln!(f)
    }
}
