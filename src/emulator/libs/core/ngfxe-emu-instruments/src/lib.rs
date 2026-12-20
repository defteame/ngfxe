// SPDX-License-Identifier: MPL-2.0

//! Observers: the poll detector, landmarks, probes, boot-guard folds, DR4T traces, the coverage table. Each is a plain,
//! host-free, `Send` value that the node calls at its place in the step (`docs/architecture/machine.md#the-step`).
//! Their lines are data ([`ngfxe_emu_core::Diag::Line`] or strings the frontend prints); lines and file formats are
//! pinned.
//!
//! | Module | Instrument | Step items |
//! |---|---|---|
//! | [`polldet`] | the poll-loop detector, `POLL` lines, the `polldet` section | 5, 8, 14 (reads), 21 |
//! | [`bootguard`] | `--fold-at`: `FOLD` lines, the `runner` section's folds | 11, 19, 21 |
//! | [`panic`](mod@panic) | panic-landmark interception, its report, the `panic` section | 12 |
//! | [`landmarks`] | resolved landmarks, the `landmarks` line | assembly |
//! | [`isa`] | the ISA tap at the two entries a Symbian ROM's tables name, its frames' lines | 12 |
//! | [`flash_check`] | SHA-256 of the guest's MCU span, read through the address space | assembly |
//! | [`trace`] | DR4T: writer, reader (versions 1 and 2), the boot-order trace fold | 14, device phase |
//! | [`dr4tcmp`] | two DR4T traces compared, streamed (`ngfxe trace diff`) | — |
//! | [`observer`] | the bus observer: DR4T records, the poll detector's reads, the probe slot | 14, device phase |
//! | [`coverage`] | the coverage table (`--coverage`, `--coverage-out`) | device phase, end of run |
//! | [`probe`] | `--mmio-log`, `--mmio-hist`, `--uem-log`, `--watch`, `--pc-hist`, `--watch-pc` | 9, 14, device phase |
//! | [`swilog`] | `--swi-log`: each SWI and the `r0` its caller resumes with | 15 |
//! | [`knobs`] | [`knobs::RunKnobs`]: what every node crate takes of a run | the build |
//!
//! `no_std` + `alloc`, no host access, no global state. Floating point appears only where a report prints a `%f` (one
//! IEEE division and a correctly rounded conversion, `probe::fixed`); nothing the machine does depends on it.

#![no_std]

extern crate alloc;

pub mod bootguard;
pub mod coverage;
pub mod dr4tcmp;
pub mod flash_check;
pub mod isa;
pub mod knobs;
pub mod landmarks;
pub mod observer;
pub mod panic;
pub mod polldet;
pub mod probe;
pub mod swilog;
pub mod trace;
