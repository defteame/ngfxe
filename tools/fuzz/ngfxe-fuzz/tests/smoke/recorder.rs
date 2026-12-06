// SPDX-License-Identifier: MPL-2.0

//! The smoke's global allocator: `System`, recording each request's size first, so a trial reads the largest single
//! request a harness made ([`largest_since`]). The smoke's one module with `unsafe` (repo-policy.toml `[unsafe]`).

#![allow(unsafe_code)] // the recording allocator (repo-policy.toml [unsafe])

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

thread_local! {
    /// The largest request this thread made since the last [`largest_since`].
    static LARGEST: Cell<usize> = const { Cell::new(0) };
}

fn note(size: usize) {
    let _ = LARGEST.try_with(|l| l.set(l.get().max(size)));
}

/// The allocator: `System`, recording each request's size first.
struct Recorder;

// SAFETY: every method passes its arguments unchanged to `System`, so the caller's obligations are `System`'s; the
// recording touches only a `const`-initialised thread-local `Cell` (no allocation, no lock).
unsafe impl GlobalAlloc for Recorder {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        note(layout.size());
        // SAFETY: the caller's contract for `alloc`, forwarded
        unsafe { System.alloc(layout) }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        note(layout.size());
        // SAFETY: the caller's contract for `alloc_zeroed`, forwarded
        unsafe { System.alloc_zeroed(layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        note(new_size);
        // SAFETY: the caller's contract for `realloc`, forwarded
        unsafe { System.realloc(ptr, layout, new_size) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        // SAFETY: the caller's contract for `dealloc`, forwarded
        unsafe { System.dealloc(ptr, layout) }
    }
}

#[global_allocator]
static RECORDER: Recorder = Recorder;

/// The largest request this thread made while `f` ran.
pub(crate) fn largest_since(f: impl FnOnce()) -> usize {
    let _ = LARGEST.try_with(|l| l.set(0));
    f();
    LARGEST.try_with(Cell::get).unwrap_or(0)
}
