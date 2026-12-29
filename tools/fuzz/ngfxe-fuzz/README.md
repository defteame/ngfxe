<!-- SPDX-License-Identifier: MPL-2.0 -->

# ngfxe-fuzz

The workspace's fuzz harnesses: one for each family of parsers, each a thin function over the parsers' public entry
points that takes the fuzzer's bytes, with its synthetic seeds. A `dev` crate, never shipped (native only). Two drivers
run the same functions, so neither can drift: `tools/fuzz/ngfxe-fuzz-targets/` (cargo-fuzz and libFuzzer, in the long
tier) and this crate's `tests/smoke.rs` (stable Rust, thousands of generated and mutated inputs a harness, in the fast
tier).

## The harnesses

| Harnesses | What they read |
|---|---|
| `d4sn`, `snap_schema`, `dr4t`, `lst1` | snapshots and their schema; the DR4T and LST1 traces |
| `xlat_profile` | the DSP translator's profile, which a phone's folder keeps |
| `scenario`, `keys`, `replay_log`, `proto` | the scenario language, `--keys`, the replay log, every protocol decoder |
| `session_spec`, `args_native`, `args_values` | the session's option specs; `ngfxe run`'s grammar and its values' |
| `keymap`, `phone_files` | the key map; the phone folder's files |
| `mcu`, `signatures` | an MCU image's facts; the landmark sets and `ngfxe.signatures/1` |
| `codec`, `crypt`, `kb`, `vfs_path` | the decompressors, the cipher's guards, the knowledge base, the VFS paths |
| `installer`, `archive`, `dp`, `phoenix`, `ppm`, `pm`, `symbian` | each format crate, probed, opened and walked |
| `fbus`, `gsm` | the FBUS receiver and the scripted PC end; the GSM decoders |
| `gateway`, `ipnet`, `syncml`, `pc_link`, `link_guard`, `ws` | the gateway's content rules, the operator's IP network, its mail service and its Sync service, the PC's readers, what connects to a PC tool's port, a WebSocket client's frames |
| `content` | what a person drops onto the phone: archives, JADs, pictures, contacts, an install's plans |
| `media`, `mms`, `mail` | a phone's file: its kind, whether it is whole, the names it is saved under; a multimedia message and the parts in its parts; an e-mail, read and written |
| `frames` | a picture's every frame: a GIF's with their disposals, a wireless bitmap |
| `personal` | a phone's contacts, messages, calendar and calls as it answers them, and the files they are exported as |
| `phone_media`, `cnt`, `fat`, `lffs`, `volumes` | a phone's flash image: its stores and every file in them; the sector store, the FAT volume, a Series 60 phone's drive and a DiskOnChip's volumes alone |
| `files_followed` | a phone's files as the apps follow them while it runs, and the zip they are exported as |
| `picture`, `images`, `registry` | a camera's picture and the microphone's WAV; the pre-built images' manifest and gzip members; a registry's index and parts |
| `skin` | a person's skin package: the archive and its folder, the manifest, an SVG picture's profile, outlines imported from a drawing, SVG path data, the pictures |

A harness passes when nothing panics, each property it states holds (a buffer re-saved is the same, a parsed text
writes back to itself) and no allocation asks for more than 2 GiB; an error is fine. An open finding is pinned in
`tests/smoke.rs`'s `KNOWN_ALLOCATIONS` with a minimal input, a fixed one in `FIXED_ALLOCATIONS` (held to the limit,
or to less where the finding was smaller). The inputs are synthetic only: the seeds come from the crates' own encoders
and `ngfxe-testkit`'s builders, and the corpora libFuzzer grows stay outside the repository. The default feature
`lzx-unwinds` runs the LZX decoder, which panics on some malformed input and is caught by unwinding; the cargo-fuzz
build turns it off.

## Running

- `cargo nextest run -p ngfxe-fuzz`: the smoke, `NGFXE_FUZZ_SMOKE_N` inputs a harness (2,000) from `NGFXE_TEST_SEED`; a
  panic names the harness and keeps its input in `target/fuzz-smoke/`.
- `cargo xtask fuzz [--secs N] [--only A,B]`: libFuzzer through `tools/fuzz/ngfxe-fuzz-targets/`.
- `cargo run -p ngfxe-fuzz --bin ngfxe-fuzz-seeds -- DIR`: every harness's seeds, into `DIR/<harness>/`.

To add a harness: its function here and its entry in `TARGETS`, with its seeds. Its cargo-fuzz target and manifest
entry in `tools/fuzz/ngfxe-fuzz-targets/` are generated from `TARGETS` by
`cargo test -p ngfxe-fuzz --test fuzz_targets -- --ignored write_fuzz_targets`, and `fuzz_targets_are_current` fails
on any difference.
