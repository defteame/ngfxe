<!-- SPDX-License-Identifier: MPL-2.0 -->

# Landmark signatures

How ngfxe finds the firmware addresses it needs, and the formats of its signature sets, for whoever writes a set or
reads a run's landmark report. A landmark is such an address, found by the shape of the code around it because it
moves in every build. A signature is one landmark with one or more variants: masked windows of a donor image in
which what moves (branch offsets, PC-relative immediates, register fields) is wild.

| Built-in set | Landmarks |
|---|---|
| `DCT4` | `assert_fail` (the assert handler) and `hw_reset_generate` (the reset routine), which the emulator intercepts; for tests, `hw_cbus_ready` (the wait for the CBUS, the serial control bus to the power chip), `delay` (a busy-wait loop), `delay_k` (the RAM address of its calibration word, a literal) and `cp15_veneer` (a Thumb-to-ARM stub draining the write buffer through the ARM's CP15 coprocessor) |
| `DCT4_UEM` | `uem_bits_ldr_word`, `uem_bits_ldr_byte`, `uem_boot_ldr`: the loads of two tables in the driver of the [UEM](../architecture/overview.md#words) power chip, which `ngfxe-fw mcu tables` follows; no run uses it |

Two forms share one set type and one resolver, the `sig` module of `ngfxe-fw-mcu`
(`src/firmware-tools/libs/image/ngfxe-fw-mcu/src/sig.rs`):

- The model, `ngfxe.emu.signatures/2`: per variant its mask, the SHA-256 of the masked window and a lossy 16-bit
  prefilter tag, and no firmware byte. The built-in sets are Rust constants in this form.
- The file, `ngfxe.signatures/1`: TOML with each window's masked bytes, for `ngfxe run --signatures FILE`. Its
  patterns are firmware bytes: keep it out of git.

## The model

A set (`SetDef`) has a `flash_base`, the flash address of image offset 0, and 1–24 landmarks with unique names, in
reporting order. A landmark (`SigDef`) has a `name` (1–31 bytes), a `kind` (`Kind::Code` or `Kind::Literal`) and 1–12
variants, in the order their hits are counted. A variant (`VariantDef`):

| Field | Rule |
|---|---|
| `isa` | `Isa::Thumb` (stride 2) or `Isa::Arm` (stride 4): the alignment of a match |
| `mask` | 12–96 bytes, a whole number of instructions; `FF` significant, `00` wild, a partial byte (`F8`) allowed |
| `sha256` | the SHA-256 of the masked window |
| `tag` | the prefilter tag |
| `addend` | added to a code match, within ±`0x7FFFFF` |
| `lit_off` | `Some(offset)` exactly on a literal landmark: the value's offset from the match, 0–255 |
| `donor`, `donor_va` | provenance only: the donor image and the flash address the window was cut at |

The anchor is derived: the longest run of `FF` mask bytes, the first of equal runs. A set in the model loads only
if every variant has an anchor of at least 3 bytes (for the prefilter) and at least 64 significant bits (set mask bits),
so that no digest can be inverted by enumeration.

A set's identity (`SetDef::identity`) is the SHA-256 of these bytes, all integers little-endian and every length a
`u64`, the donors left out:

```text
len("ngfxe.emu.signatures/2") "ngfxe.emu.signatures/2"  flash_base:u32  len(landmarks)
per landmark:  len(name) name  kind:u8 (0 code, 1 literal)  len(variants)
per variant:   isa:u8 (0 thumb, 1 arm)  len(mask) mask  sha256[32]  tag:u16  addend:i32
               lit_off: 00 (none) or 01 off:u8
```

## The digest and the tag

- Digest: `SHA-256(w[0] & m[0] ‖ w[1] & m[1] ‖ … ‖ w[len-1] & m[len-1])` over the window `w` and the mask `m`. A /1
  pattern is exactly these masked bytes, so a /1 file converts to the model by hashing its patterns (the result loads
  only if every variant meets the model's floors).
- Tag: the first three bytes of the anchor as `k = b0 << 16 | b1 << 8 | b2`, then `(k × 0x9E3779B1 mod 2³²) >> 16`.
  About 2⁸ three-byte strings share each tag, so a tag names no firmware bytes. A /1 variant whose anchor is shorter
  takes `k` from the whole anchor, big-endian.

## Resolution

For each variant, every start `s` with `s ≡ 0 (mod stride)`, `s + len ≤ n` and a masked-window digest equal to
`sha256` is a hit. The resolver finds them in one pass: a position whose three-byte tag a variant wants is a
candidate at `s = position − anchor offset`, and the digest decides. A match implies the tag, so the prefilter loses no
hit.

Hits are counted variant by variant in set order, each in ascending address, into one accumulator per landmark:

- a code hit's value is `flash_base + s + addend`, in 32-bit arithmetic;
- a literal hit's value is the big-endian word at `s + lit_off`; a literal whose word does not lie wholly inside
  the image counts as a hit and adds no value;
- distinct values are kept in first-seen order, at most 8; a ninth sets an overflow flag.

A landmark is RESOLVED with exactly one value and no overflow, MISS with no value (also when its only hits are
literals outside the image), and AMBIGUOUS otherwise; there is never a tiebreak. The diagnostic line
(`SigSet::sigdump`) is `[sigdump]`, an optional tag, then per landmark in set order `name=0x%08X`, `name=MISS` or
`name=AMBIG(n)` (`n` the distinct values kept), each item after one space. The emulator resolves over the image's MCU
span, never a whole die.

## The `ngfxe.signatures/1` file

Strict TOML: an unknown key anywhere is an error, and a file that breaks any rule is refused whole. A sample (synthetic
bytes):

```toml
schema = "ngfxe.signatures/1"
flash_base = 0x01000000

[[sig]]
name = "twohalf"
kind = "code"
  [[sig.variant]]
  isa = "thumb"
  donor = "synthetic"
  donor_va = 0x01000000
  addend = 0
  pattern = "B5 70 1C 00 1C 11 F0 00 F8 00 20 0D"
  mask    = "FF FF FF 00 FF FF F8 00 F8 00 FF FF"

[[sig]]
name = "lit"
kind = "literal"
  [[sig.variant]]
  isa = "arm"
  donor_va = 0x01000000
  addend = 0
  lit_off = 0x08
  pattern = "E1 A0 02 A2 E1 A0 12 A3 00 00 00 00"
  mask    = "FF FF FF FF FF FF FF FF 00 00 00 00"
```

| Key | Rule |
|---|---|
| `schema` | `ngfxe.signatures/1`; a `ngfxe.emu.signatures/2` file is refused by name |
| `flash_base` | required; an integer in `u32` range: the flash address of the MCU span's first byte (`0x01000000` on DCT-4), which nothing checks |
| `[[sig]]` | 1–24 tables: `name` (1–31 bytes, unique), `kind` (`"code"` or `"literal"`), 1–12 `[[sig.variant]]` |
| `isa` | required; `"thumb"` or `"arm"` |
| `donor` | optional text, provenance only |
| `donor_va` | required; an integer in `u32` range |
| `addend` | required, also on a literal; an integer within ±`0x7FFFFF` (a negative one in decimal: TOML has no signed hexadecimal) |
| `lit_off` | required on a literal (0–255), refused on a code landmark |
| `pattern`, `mask` | hexadecimal bytes of exactly two digits, separated by spaces or tabs; equal lengths of 12–96 bytes; whole instructions; at least one `FF` mask byte; `pattern & ~mask = 0` |

The model's floors on the anchor and the significant bits do not apply to a /1 file. A run reads only `assert_fail`
and `hw_reset_generate` (bit 0 of each address cleared); a file's other landmarks are resolved and reported but not
used. `ngfxe-fw mcu landmarks IMAGE --signatures FILE` resolves a file over an image's MCU span and prints its
`[sigdump]` line: the way to try one.

## Which set a run uses

`ngfxe run IMAGE` resolves the built-in set the firmware's registered build, else its pairing, names by key (`dct4`;
the 3220's 06.22 names its own, `dct4_0622`; `dct4_uem` exists, but no firmware names it); a firmware naming none
gets none, and no set reads a TIKU image yet.
`--signatures FILE` resolves a /1 file instead; a file that cannot be read or breaks a rule leaves the run going with
interception off, which it says. `--no-landmarks` (not with `--signatures`) runs with no set, intercepting nothing. The
replay log records the set (a file by its text's SHA-256, a built-in set by its identity), and `ngfxe run --replay`
refuses a log whose built-in set has changed.

## How a built-in set is made

A built-in set is generated from a hand-written recipe that holds no firmware byte (`SigRecipe`): per variant a donor,
an address, a length, an isa and the offsets forced `wild` or `keep`. The recipes and their `derive` are the
generator's, kept with it in `src/firmware-tools/libs/image/ngfxe-fw-mcu/tests/support/`. `derive` cuts the window and
masks it with `automask`, reading instructions big-endian (a Thumb halfword high byte first): in Thumb, a `BL`/`BLX`
pair becomes `F8 00 F8 00` and the immediate byte of `LDR Rd,[PC,#imm8]` and `ADR` is wild; in ARM, a `B`/`BL` keeps
only its first byte and an `LDR Rd,[PC,#±imm12]` keeps its register nibble; short branches stay significant. Then
`wild` and `keep` apply (`keep` wins). `cargo xtask gen signatures` runs it over a local firmware collection
(`NGFXE_CORPUS`), skipping loudly without one; `src/firmware-tools/libs/image/ngfxe-fw-mcu/tests/sets.rs` holds each
committed set's structure, and a changed set moves its identity, which that test pins.
