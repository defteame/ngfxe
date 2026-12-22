// SPDX-License-Identifier: MPL-2.0

//! **The code arena**: the blocks' machine code placed one after another in a few large chunks, rather than each block
//! in its own mapping.
//!
//! **Why** \[C\]: `cranelift-jit`'s default memory gives every finalized function fresh pages (a mapping a block: on
//! Windows a 64 KiB-aligned view, on Linux a page-aligned one), so every block's code starts at offset 0 of a page. The
//! lines a block runs on every entry then fall in the same few sets of the core's L1 instruction cache (indexed by
//! address bits 6–11): measured, the busiest set held four times the mean's hot lines. In the arena the blocks start
//! anywhere in a page and every set takes its share.
//!
//! **Two ways** ([`CodeArena`]; sealed by default):
//! - **packed**: chunks mapped readable, writable and executable once, blocks packed with no gap (half the pages; on
//!   Linux, 2 MiB-aligned chunks advised to transparent huge pages when asked, [`crate::NativeOptions::huge`]). Each
//!   block starts at the next offset aligned to [`ALIGN`], so a block written while another runs never writes a line
//!   the running one fetches.
//! - **sealed**: no page writable and executable at once. Chunks are mapped readable and writable; each block lies on
//!   pages no other block shares, made readable and executable (never writable again) when its module finalizes it. The
//!   next block starts on the next page **at the offset where this one ended**, so the starts still cover every set (as
//!   many pages as `cranelift-jit`'s memory).
//!
//! Every compiler of an executor (its threads) places into the same arena, under its lock. The chunks are unmapped when
//! the arena's last holder (the executor or one of its compilers) is dropped; no block runs after that (the executor's
//! `run` borrows it).
//!
//! **Exact by construction**: the code is the same bytes wherever it lies (`cranelift-jit` writes it and patches its
//! relocations, the trampolines' addresses, into the place it is given); no block depends on where another lies (a link
//! names a block by its index, `crate::jit`).
//!
//! **Not used** on hosts other than x86-64 (their instruction caches need an explicit synchronisation between writing
//! and running code, which this arena does not make) or where the host refuses the mapping (a hardened runtime): the
//! executor then falls back to `cranelift-jit`'s own memory.

#![allow(unsafe_code)] // repo-policy.toml [unsafe]: executable memory mapped and protected, handed to cranelift-jit to write a block's code into

use std::io;
use std::sync::{Arc, Mutex, PoisonError};

use cranelift_jit::{BranchProtection, JITMemoryKind, JITMemoryProvider, SystemMemoryProvider};
use cranelift_module::{ModuleError, ModuleResult};

/// A chunk's bytes (2 MiB: one transparent huge page on x86-64 Linux).
pub(crate) const CHUNK: usize = 2 << 20;

/// A block's alignment in the arena: 64 bytes, so no cache line holds two blocks' code.
const ALIGN: usize = 64;

/// Where the executor's blocks' code is placed ([`crate::NativeOptions::arena`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CodeArena {
    /// `cranelift-jit`'s own memory: a mapping a block, every block at a page's start.
    Off,
    /// Packed in chunks mapped readable, writable and executable once.
    Packed,
    /// In chunks whose pages are each made executable once and never written again, a block's pages its own, its start
    /// at the offset where the block before it ended.
    Sealed,
}

/// What the arena placed (its counts, for the executor's report).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Placed {
    /// Chunks mapped.
    pub chunks: u64,
    /// Of them, advised to huge pages (Linux).
    pub huge: u64,
    /// Blocks placed in the arena.
    pub blocks: u64,
    /// Their code's bytes.
    pub bytes: u64,
    /// The bytes skipped between them (their alignment; sealed, the rest of a block's last page and as much of the next
    /// block's first).
    pub padding: u64,
    /// Blocks the arena could not place (a chunk refused): placed in `cranelift-jit`'s own memory.
    pub refused: u64,
}

/// The arena's state, under its lock.
struct Inner {
    /// The mappings (each unmapped when dropped).
    chunks: Vec<region::Allocation>,
    /// The next free byte of the last chunk, and its end.
    at: usize,
    end: usize,
    /// Sealed (else packed).
    sealed: bool,
    /// A page's bytes, as the host protects them: 4 KiB, or 16 where the kernel was built so.
    page: usize,
    /// Chunks advised to huge pages (Linux; packed only).
    huge: bool,
    placed: Placed,
}

// SAFETY: the chunks are plain memory owned by the arena; their addresses are handed out only under the lock and nothing
// here dereferences them -- the arena's state may move between the threads that hold it (an executor's compilers)
unsafe impl Send for Inner {}

/// The code arena, shared by an executor's compilers.
#[derive(Clone)]
pub(crate) struct Arena(Arc<Mutex<Inner>>);

impl Arena {
    /// An arena of the kind `kind` asks for, its chunks advised to huge pages when `huge` (Linux, packed), or none: not
    /// asked, not x86-64, or the host refuses such memory (its first chunk is mapped here).
    pub(crate) fn new(kind: CodeArena, huge: bool) -> Option<Arena> {
        if kind == CodeArena::Off || !cfg!(target_arch = "x86_64") {
            return None;
        }
        Arena::paged(kind, huge, region::page::size())
    }

    /// [`Arena::new`]'s on any processor, with pages of `page` bytes: the host's, or a multiple of them.
    fn paged(kind: CodeArena, huge: bool, page: usize) -> Option<Arena> {
        let sealed = kind == CodeArena::Sealed;
        let mut inner = Inner {
            chunks: Vec::new(),
            at: 0,
            end: 0,
            sealed,
            page,
            huge: huge && !sealed,
            placed: Placed::default(),
        };
        inner.chunk(CHUNK).ok()?;
        Some(Arena(Arc::new(Mutex::new(inner))))
    }

    /// The counts so far.
    pub(crate) fn placed(&self) -> Placed {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).placed
    }

    /// A memory provider for one compiler's module: code from the arena, anything else (none, for the blocks' modules)
    /// from `cranelift-jit`'s own memory.
    pub(crate) fn provider(&self) -> Box<dyn JITMemoryProvider + Send> {
        let (sealed, page) = {
            let g = self.0.lock().unwrap_or_else(PoisonError::into_inner);
            (g.sealed, g.page)
        };
        Box::new(Provider {
            arena: self.clone(),
            sealed,
            page,
            pending: Vec::new(),
            other: SystemMemoryProvider::new(),
        })
    }

    /// `size` bytes of code, aligned to `align` and the arena's own ([`ALIGN`]): their address, or none (a chunk refused).
    fn code(&self, size: usize, align: u64) -> Option<*mut u8> {
        let mut g = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let a = usize::try_from(align).unwrap_or(usize::MAX).max(ALIGN);
        if !a.is_power_of_two() || a > g.page || size == 0 {
            return None;
        }
        let mut at = g.at.checked_add(a - 1)? & !(a - 1);
        if at.checked_add(size)? > g.end {
            // a fresh chunk: the rest of the last one stays unused
            let n = size.checked_add(CHUNK - 1)? / CHUNK * CHUNK;
            if g.chunk(n).is_err() {
                g.placed.refused += 1;
                return None;
            }
            at = g.at;
        }
        g.placed.padding += (at - g.at) as u64;
        g.placed.blocks += 1;
        g.placed.bytes += size as u64;
        let end = at + size;
        // sealed: the next block on the page after this one's last, at the offset where this one ended -- no page holds
        // two blocks' code, the starts still spread over a page
        g.at = if g.sealed {
            end.next_multiple_of(g.page) + end % g.page
        } else {
            end
        };
        g.placed.padding += (g.at - end) as u64;
        Some(at as *mut u8)
    }
}

impl Inner {
    /// A chunk of at least `n` bytes — packed readable, writable and executable; sealed readable and writable — made the
    /// current one.
    fn chunk(&mut self, n: usize) -> Result<(), region::Error> {
        // on Linux a huge page must lie on a 2 MiB boundary: one chunk more mapped, the aligned part used
        let slack = if self.huge && cfg!(target_os = "linux") {
            CHUNK
        } else {
            0
        };
        let prot = if self.sealed {
            region::Protection::READ_WRITE
        } else {
            region::Protection::READ_WRITE_EXECUTE
        };
        let mut map = region::alloc(n + slack, prot)?;
        let base = map.as_mut_ptr::<u8>() as usize;
        let start = if slack != 0 {
            (base + CHUNK - 1) & !(CHUNK - 1)
        } else {
            base
        };
        let end = start + n;
        if slack != 0 && advise_huge(start, n) {
            self.placed.huge += 1;
        }
        self.placed.chunks += 1;
        self.chunks.push(map);
        self.at = start;
        self.end = end;
        Ok(())
    }
}

/// `[start, start + n)` advised to transparent huge pages (Linux's `madvise(MADV_HUGEPAGE)`): whether the kernel took it.
#[cfg(target_os = "linux")]
fn advise_huge(start: usize, n: usize) -> bool {
    // SAFETY: the range lies inside a mapping this arena owns (`Inner::chunk`); the advice changes how the kernel backs
    // it, not its contents or protection
    unsafe { libc::madvise(start as *mut libc::c_void, n, libc::MADV_HUGEPAGE) == 0 }
}

#[cfg(not(target_os = "linux"))]
fn advise_huge(_start: usize, _n: usize) -> bool {
    false
}

/// A compiler's view of the arena ([`Arena::provider`]).
struct Provider {
    arena: Arena,
    /// The arena is sealed: the blocks placed since the last finalize, to be made executable then.
    sealed: bool,
    /// The arena's page ([`Inner::page`]).
    page: usize,
    pending: Vec<(usize, usize)>,
    other: SystemMemoryProvider,
}

impl JITMemoryProvider for Provider {
    fn allocate(&mut self, size: usize, align: u64, kind: JITMemoryKind) -> io::Result<*mut u8> {
        match kind {
            JITMemoryKind::Executable => match self.arena.code(size, align) {
                Some(p) => {
                    if self.sealed {
                        self.pending.push((p as usize, size));
                    }
                    Ok(p)
                }
                // a chunk refused: this block in cranelift-jit's own memory
                None => self.other.allocate(size, align, kind),
            },
            _ => self.other.allocate(size, align, kind),
        }
    }

    unsafe fn free_memory(&mut self) {
        // SAFETY: the caller's (cranelift-jit's contract): nothing of this module's runs after it; the arena's chunks
        // stay until its last holder is dropped
        unsafe { self.other.free_memory() };
    }

    /// Packed, the arena's code is executable as written (x86-64's instruction fetch is coherent with its stores; the
    /// code's address reaches the thread that runs it through a channel, after the writes); sealed, each block placed
    /// since the last finalize has its pages made readable and executable — pages no other block's code shares and no
    /// one writes again. The rest as `cranelift-jit` does.
    fn finalize(&mut self, branch_protection: BranchProtection) -> ModuleResult<()> {
        for (p, n) in self.pending.drain(..) {
            let lo = p & !(self.page - 1);
            let hi = (p + n).next_multiple_of(self.page);
            // SAFETY: `[lo, hi)` lies inside a chunk the arena owns, on pages only this block's code occupies
            // (`Arena::code`'s sealed rule), written by its module and finalized now: no one writes them again
            unsafe { region::protect(lo as *const u8, hi - lo, region::Protection::READ_EXECUTE) }.map_err(|e| {
                ModuleError::Allocation {
                    err: io::Error::other(format!("the code arena's pages made executable: {e}")),
                }
            })?;
        }
        self.other.finalize(branch_protection)
    }
}

#[cfg(test)]
mod tests {
    use super::{ALIGN, Arena, CodeArena};

    /// Sealed, a block's pages are its own whatever a page's size, and the next starts at the offset where it ended, so
    /// the starts still fall all over a page.
    #[test]
    fn a_sealed_block_shares_no_page_of_either_size() {
        for page in [4_usize << 10, 16 << 10] {
            if !page.is_multiple_of(region::page::size()) {
                continue;
            }
            let a = Arena::paged(CodeArena::Sealed, false, page).expect("plain memory");
            let mut last: Option<(usize, u64)> = None;
            let mut starts = std::collections::BTreeSet::new();
            for size in (0..400).map(|k| 40 + k * 97 % 9000) {
                let p = a.code(size, 16).expect("a block placed") as usize;
                assert_eq!(p % ALIGN, 0);
                let chunk = a.placed().chunks;
                if let Some((end, of)) = last
                    && of == chunk
                {
                    assert!(p / page > (end - 1) / page, "{page}: a page of two blocks");
                    assert_eq!(p % page, end.next_multiple_of(ALIGN) % page);
                }
                starts.insert(p % page / ALIGN);
                last = Some((p + size, chunk));
            }
            assert!(starts.len() > 40, "{page}: {} starts", starts.len());
        }
    }
}
