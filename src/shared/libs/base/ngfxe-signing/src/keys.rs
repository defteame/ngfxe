// SPDX-License-Identifier: MPL-2.0

//! ngfxe's own public keys: what its programs trust for ngfxe's registry and for the desktop programs' updates. Two,
//! the current one and a backup, so a key can be retired by a release that already trusts the next. ngfxe's are made
//! by its hosting, which keeps both private keys in its secret store, hands the current one to the publishing
//! workflows and writes the public keys here; a registry of one's own (a fork, a self-hosted one) writes its keys here
//! with `cargo xtask registry keys`. A tree where neither has run holds both empty: then nothing of ngfxe's verifies,
//! and the programs say so.

/// The current key: lower-case hexadecimal of its 32 bytes; empty when none is set.
pub const CURRENT: &str = "5386abd60d2e242d043f0f998f1991b62e7d0a194a29f3527fffa86f12cc6116";

/// The backup key: the same; empty when none is set.
pub const BACKUP: &str = "6040492f91a350c8b9f937681878d71bb45026cd4220510e7210316d6a352dcd";
