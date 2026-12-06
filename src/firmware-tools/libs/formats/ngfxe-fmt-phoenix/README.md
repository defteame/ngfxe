<!-- SPDX-License-Identifier: MPL-2.0 -->

# ngfxe-fmt-phoenix

Nokia's flash files: the Phoenix containers (`.fls`, `.fia`) with their records, sums and address spaces, BB5's
partitions and DCT-3's FIASCO files. A `fw-formats` library (`no_std`, bounded); BB5 partitions
are held to their SHA-1s.

It never decrypts: an MCU image's `@flash:cpu` is ciphertext, which `ngfxe-fw-crypt` decrypts. The tests build their
files in code (`ngfxe_testkit::synth::phoenix`, `synth::bb5`); `tests/corpus.rs` walks the corpus's real files against
`tests/golden/fls-walk.tsv`.

## Credits

Written from measurements of the files. Two other readers were read for facts only [R]: g3gg0's
[TriX](https://github.com/g3gg0/TriX) (published with no licence), a description of the container and a black-box
reference where it reads a record right, and the firmware manager of
[nokia-dct3-emulator](https://github.com/djr-747/nokia-dct3-emulator) (GPL-2.0), whose FIASCO block length the files
contradict [C:fw] (`src/fiasco.rs`).
