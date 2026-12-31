<!-- SPDX-License-Identifier: MPL-2.0 -->

# Landmark signatures

This page covers how ngfxe finds the firmware addresses it needs, and the formats of its signature sets. It is for
whoever writes a set or reads a run's landmark report.

A landmark is one of these addresses. ngfxe finds it by the shape of the code around it, because it moves in every
build.

A signature is one landmark with one or more variants. A variant is a masked window of a donor image, in which what
moves (branch offsets, PC-relative immediates, register fields) is wild.

The built-in sets:

| Built-in set | Landmarks |
|---|---|
| `DCT4` | `assert_fail` (the assert handler) and `hw_reset_generate` (the reset routine), which the emulator intercepts; for tests, `hw_cbus_ready` (the wait for the CBUS, the serial control bus to the power chip), `delay` (a busy-wait loop), `delay_k` (the RAM address of its calibration word, a literal) and `cp15_veneer` (a Thumb-to-ARM stub draining the write buffer through the ARM's CP15 coprocessor) |
| `DCT4_UEM` | `uem_bits_ldr_word`, `uem_bits_ldr_byte`, `uem_boot_ldr`: the loads of two tables in the driver of the [UEM](../architecture/overview.md#words) power chip, which `ngfxe-fw mcu tables` follows; no run uses it |
| `DCT4_0622` | the DCT-4 landmarks of the 3220's 06.22 and the 6020's builds from 04.50 on: `assert_fail` and `hw_reset_generate` cut from 06.22 itself, since `DCT4` matches neither there, and `DCT4`'s other four as they are |
| `DCT4_0620` | the DCT-4 landmarks of the 8310's 06.20: `hw_reset_generate` and `hw_cbus_ready` cut from 06.20 itself, since `DCT4` matches neither there, and `DCT4`'s other four as they are. `assert_fail` resolves to nothing: every assertion that ends that software goes through its reset routine, and its handler can return, so a stop there would end runs that go on. `cp15_veneer` isn't in that software |

Signature sets have two forms. Both share one set type and one resolver, the `sig` module of `ngfxe-fw-mcu`
(`src/firmware-tools/libs/image/ngfxe-fw-mcu/src/sig.rs`):

- The model, `ngfxe.emu.signatures/2`: per variant its mask, the SHA-256 of the masked window and a lossy 16-bit
  prefilter tag, and no firmware byte. The built-in sets are Rust constants in this form.
- The file, `ngfxe.signatures/1` (/1 below): TOML with each window's masked bytes, for `ngfxe run --signatures FILE`.
  Its patterns are firmware bytes, so keep it out of git.

## The model

A set (`SetDef`) has:

- a `flash_base`, the flash address of image offset 0;
- 1–24 landmarks with unique names, in reporting order.

A landmark (`SigDef`) has:

- a `name`, 1–31 bytes;
- a `kind`, `Kind::Code` or `Kind::Literal`;
- 1–12 variants, in the order their hits are counted.

A variant (`VariantDef`) has these fields:

| Field | Rule |
|---|---|
| `isa` | `Isa::Thumb` (stride 2) or `Isa::Arm` (stride 4): the alignment of a match |
| `mask` | 12–96 bytes, a whole number of instructions; `FF` significant, `00` wild, a partial byte (`F8`) allowed |
| `sha256` | the SHA-256 of the masked window |
| `tag` | the prefilter tag |
| `addend` | added to a code match, within ±`0x7FFFFF` |
| `lit_off` | `Some(offset)` exactly on a literal landmark: the value's offset from the match, 0–255 |
| `donor`, `donor_va` | provenance only: the donor image and the flash address the window was cut at |

A variant's anchor is derived: the longest run of `FF` mask bytes, the first of equal runs.

A set in the model loads only if every variant meets the model's floors:

- an anchor of at least 3 bytes, for the prefilter;
- at least 64 significant bits (set mask bits), so that no digest can be inverted by enumeration.

### A set's identity

A set's identity (`SetDef::identity`) is the SHA-256 of the bytes below. All integers are little-endian, every length
is a `u64`, and the donors are left out.

```text
len("ngfxe.emu.signatures/2") "ngfxe.emu.signatures/2"  flash_base:u32  len(landmarks)
per landmark:  len(name) name  kind:u8 (0 code, 1 literal)  len(variants)
per variant:   isa:u8 (0 thumb, 1 arm)  len(mask) mask  sha256[32]  tag:u16  addend:i32
               lit_off: 00 (none) or 01 off:u8
```

## The digest and the tag

The digest is `SHA-256(w[0] & m[0] ‖ w[1] & m[1] ‖ … ‖ w[len-1] & m[len-1])`, over the window `w` and the mask `m`.

A /1 pattern is exactly these masked bytes, so a /1 file converts to the model by hashing its patterns. The result
loads only if every variant meets the model's floors.

The tag is `(k × 0x9E3779B1 mod 2³²) >> 16`, where `k = b0 << 16 | b1 << 8 | b2` holds the first three bytes of the
anchor. About 2⁸ three-byte strings share each tag, so a tag names no firmware bytes. A /1 variant whose anchor is
shorter takes `k` from the whole anchor, big-endian.

## Resolution

For each variant, every start `s` with `s ≡ 0 (mod stride)`, `s + len ≤ n` and a masked-window digest equal to
`sha256` is a hit.

The resolver finds the hits in one pass. A position whose three-byte tag a variant wants is a candidate at
`s = position − anchor offset`, and the digest decides. A match implies the tag, so the prefilter loses no hit.

The resolver counts hits variant by variant in set order, each in ascending address, into one accumulator per landmark:

- A code hit's value is `flash_base + s + addend`, in 32-bit arithmetic.
- A literal hit's value is the big-endian word at `s + lit_off`. A literal whose word does not lie wholly inside the
  image counts as a hit and adds no value.
- Distinct values are kept in first-seen order, at most 8. A ninth sets an overflow flag.

A landmark is:

- RESOLVED with exactly one value and no overflow;
- MISS with no value, also when its only hits are literals outside the image;
- AMBIGUOUS otherwise.

There is never a tiebreak.

The diagnostic line (`SigSet::sigdump`) is `[sigdump]`, an optional tag, then per landmark in set order `name=0x%08X`,
`name=MISS` or `name=AMBIG(n)`, where `n` counts the distinct values kept. Each item comes after one space.

The emulator resolves over the image's MCU span, never a whole die.

## The `ngfxe.signatures/1` file

A /1 file is strict TOML. An unknown key anywhere is an error, and a file that breaks any rule is refused whole.

A sample, with synthetic bytes:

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

The keys:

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

The model's floors on the anchor and the significant bits do not apply to a /1 file.

A run reads only `assert_fail` and `hw_reset_generate`, with bit 0 of each address cleared. A file's other landmarks are
resolved and reported but not used. A run halts at a failed assertion and at a reset the software does not plan. In the
apps a phone whose assertion failed restarts by its own reset instead, as a real one does; after three such restarts in
a row, none of which ran for five minutes, it halts there too.

`ngfxe-fw mcu landmarks IMG --signatures FILE` is the way to try a file. It resolves the file over an image's MCU span
and prints its `[sigdump]` line.

## Which set a run uses

`ngfxe run IMAGE` resolves the built-in set the firmware's registered build, else its pairing, names by key (`dct4`; the
3220's 06.22 and the 6020's 05.22 name `dct4_0622`, the 8310's 06.20 `dct4_0620`). `dct4_uem` exists, but no firmware
names it. A firmware naming none gets none, and no set reads a TIKU image yet.

Flags:

- `--signatures FILE` resolves a /1 file instead. A file that cannot be read or breaks a rule leaves the run going with
  interception off, which it says.
- `--no-landmarks` (not with `--signatures`) runs with no set, intercepting nothing.

The replay log records the set: a file by its text's SHA-256, a built-in set by its [identity](#a-sets-identity).
`ngfxe run --replay` refuses a log whose built-in set has changed.

## How a built-in set is made

A built-in set is generated from a hand-written recipe (`SigRecipe`) that holds no firmware byte. Per variant, a recipe
holds:

- a donor;
- an address;
- a length;
- an isa;
- the offsets forced `wild` or `keep`;
- an addend;
- on a literal landmark, the literal's offset from the match (`lit_off`);
- a note on why the variant exists.

The recipes and their `derive` are the generator's, kept with it in
`src/firmware-tools/libs/image/ngfxe-fw-mcu/tests/support/`.

How `derive` cuts and masks a variant's window, in order:

1. It cuts the window.
2. It masks the window with `automask`, which reads instructions big-endian (a Thumb halfword high byte first):
   - In Thumb, a `BL`/`BLX` pair becomes `F8 00 F8 00`, and the immediate byte of `LDR Rd,[PC,#imm8]` and `ADR` is
     wild.
   - In ARM, a `B`/`BL` keeps only its first byte, and an `LDR Rd,[PC,#±imm12]` keeps its register nibble.
   - Short branches stay significant.
3. It applies `wild` and `keep` (`keep` wins).

`cargo xtask gen signatures` runs the generator over a local firmware collection (`NGFXE_CORPUS`) and fails without
one. `cargo xtask gen signatures --check` skips loudly without one.

`src/firmware-tools/libs/image/ngfxe-fw-mcu/tests/sets.rs` holds each committed set's structure. A changed set moves its
identity, which that test pins.
