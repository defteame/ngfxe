<!-- SPDX-License-Identifier: MPL-2.0 -->

# ngfxe-fw-crypt

The flash ciphers, DCT4Crypt and the TIKU and WD2 cipher: a profile chosen per container, key recovery, verification
and a guard against enciphering plaintext. A data file its build keeps enciphered, such as an 8310 language pack, is
read with the cipher and the key of the build's MCU image. A `fw-foundation` library (`no_std`, no I/O), used by the
facade's `decrypt`.

No key is in the repository: every key is recovered from the image's own bytes, and a ladder gives no output unless a
key verifies. The image checks a ladder needs (end pointer, checksum, banner, a WD2 core's ROM digests) are
`ngfxe-fw-mcu`'s, passed in by the caller. The tests encrypt images made in code with the test kit's slow reference
(`ngfxe_testkit::synth::crypt`); `ngfxe-tests`' trial `dct4_chain` decrypts real ones.

## Credits

Written from measurements and published descriptions. The DCT-4 cipher is DCT4Crypt, worked out by g3gg0, krisha and
nok5rev and published with no licence: its three constant tables (`src/dct4crypt.rs`) hold the same values, as facts
of Nokia's format [R]. None of its code, nor of g3gg0's [TriX](https://github.com/g3gg0/TriX), is used.
