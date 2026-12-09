// SPDX-License-Identifier: MPL-2.0

//! The smoke's global allocator: `System`, recording each request's size first, so a trial reads the largest single
//! request a harness made and the most it held at once ([`asked_by`]). The smoke's one module with `unsafe`
//! (repo-policy.toml `[unsafe]`).

#![allow(unsafe_code)] // the recording allocator (repo-policy.toml [unsafe])

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

thread_local! {
    /// The largest request this thread made since the last [`asked_by`].
    static LARGEST: Cell<usize> = const { Cell::new(0) };
    /// What this thread asked for and did not give back since then (what it gives back of before, or of another thread's,
    /// takes it below zero), and the most that was.
    static LIVE: Cell<i64> = const { Cell::new(0) };
    static MOST: Cell<i64> = const { Cell::new(0) };
}

/// A size as the counts have it.
fn signed(size: usize) -> i64 {
    i64::try_from(size).unwrap_or(i64::MAX)
}

/// A request of `size` bytes in place of `old` of before.
fn note(size: usize, old: usize) {
    let _ = LARGEST.try_with(|l| l.set(l.get().max(size)));
    let live = LIVE.try_with(|l| {
        l.set(l.get().saturating_add(signed(size)).saturating_sub(signed(old)));
        l.get()
    });
    let _ = MOST.try_with(|m| m.set(m.get().max(live.unwrap_or(0))));
}

/// The allocator: `System`, recording each request's size first.
struct Recorder;

// SAFETY: every method passes its arguments unchanged to `System`, so the caller's obligations are `System`'s; the
// recording touches only `const`-initialised thread-local `Cell`s (no allocation, no lock).
unsafe impl GlobalAlloc for Recorder {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        note(layout.size(), 0);
        // SAFETY: the caller's contract for `alloc`, forwarded
        unsafe { System.alloc(layout) }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        note(layout.size(), 0);
        // SAFETY: the caller's contract for `alloc_zeroed`, forwarded
        unsafe { System.alloc_zeroed(layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        note(new_size, layout.size());
        // SAFETY: the caller's contract for `realloc`, forwarded
        unsafe { System.realloc(ptr, layout, new_size) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        let _ = LIVE.try_with(|l| l.set(l.get().saturating_sub(signed(layout.size()))));
        // SAFETY: the caller's contract for `dealloc`, forwarded
        unsafe { System.dealloc(ptr, layout) }
    }
}

#[global_allocator]
static RECORDER: Recorder = Recorder;

/// What a thread asked of the allocator, bytes.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Asked {
    /// The largest single request.
    pub(crate) largest: usize,
    /// The most it held at once.
    pub(crate) held: usize,
}

/// What this thread asked for while `f` ran.
pub(crate) fn asked_by(f: impl FnOnce()) -> Asked {
    let _ = LARGEST.try_with(|l| l.set(0));
    let _ = LIVE.try_with(|l| l.set(0));
    let _ = MOST.try_with(|m| m.set(0));
    f();
    Asked {
        largest: LARGEST.try_with(Cell::get).unwrap_or(0),
        held: MOST
            .try_with(Cell::get)
            .map_or(0, |m| usize::try_from(m).unwrap_or(usize::MAX)),
    }
}
