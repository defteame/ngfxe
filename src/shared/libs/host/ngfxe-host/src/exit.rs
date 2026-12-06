// SPDX-License-Identifier: MPL-2.0

//! The programs' exit codes: one table for `ngfxe` and `ngfxe-fw` (through the tools' host services) and for what
//! runs beneath them (the scenario tiers' runner). xtask keeps its own: 0 done, 1 a failure, 2 a malformed command line
//! or any other error, 77 a skip, and a program it runs passes its code through.

/// Done, as asked (a comparison: the same).
pub const OK: u8 = 0;
/// A failure: a comparison that differs, a replay that diverged, a failed scenario, a flash that is not the SHA-256
/// asked for (`--expect-flash-sha256`).
pub const FAILURE: u8 = 1;
/// A malformed command line.
pub const USAGE: u8 = 2;
/// Rejected, unsupported or not found: a file that does not read, an image that does not decode, a machine that
/// cannot be built as asked, a refused snapshot.
pub const REJECTED: u8 = 3;
/// A job done in part.
pub const PARTIAL: u8 = 4;
/// Cancelled.
pub const CANCELLED: u8 = 5;
/// A limit reached.
pub const LIMIT: u8 = 6;
/// Skipped for want of firmware.
pub const SKIPPED: u8 = 77;
