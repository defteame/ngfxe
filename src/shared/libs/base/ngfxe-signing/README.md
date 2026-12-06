<!-- SPDX-License-Identifier: MPL-2.0 -->

# ngfxe-signing

ngfxe's signatures: a file's detached Ed25519 signature (`ngfxe.sig/1`), checked against the public keys a program
trusts or made from a private key's seed, and ngfxe's own two public keys. A host-free `std` library of the `base`
layer, used by what reads the files ngfxe publishes (the registry's index, the desktop programs' updates) and by
xtask, which signs them. The crate docs describe the file and the check.

ngfxe's keys are in `src/keys.rs`: the current public key and a backup. A registry of one's own (a fork, a self-hosted
one) writes its own there with `cargo xtask registry keys --repo ACCOUNT/NAME`, which writes no private key to a file
([hosting your own](../../../../../docs/architecture/registry.md#hosting-your-own)).
