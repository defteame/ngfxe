<!-- SPDX-License-Identifier: MPL-2.0 -->

# The hash folds

This page specifies, to the byte, the hashes that pin ngfxe's behaviour. It is for whoever reimplements one or checks a
golden. Golden files hold their values, so each hash is a wire format.

`ngfxe-digest` implements them. The machine digest's encoding is `ngfxe-desc`'s, and its hash is `ngfxe-catalogue`'s.
FNV is Glenn Fowler, Landon Curt Noll and Kiem-Phong Vo's hash, as [RFC 9923](https://www.rfc-editor.org/rfc/rfc9923)
specifies it. [Test vectors](#test-vectors) close the page.

Notation:

- `h` is the running value.
- `⊕` is XOR.
- Multiplication is modulo 2⁶⁴ for 64-bit folds and 2³² for 32-bit ones.
- `BE32(v)` is `[v >> 24, (v >> 16) & 0xFF, (v >> 8) & 0xFF, v & 0xFF]`, a word most significant byte first.

## FNV-1a-64 over bytes

```text
OFFSET = 0xCBF29CE484222325    PRIME = 0x00000100000001B3
fold(h, b)        = (h ⊕ b) × PRIME                      one byte
fnv1a64(h, b₀…bₙ) = fold(…fold(fold(h, b₀), b₁)…, bₙ)    starting from OFFSET
```

A fold continues from any prefix: `fnv1a64(fnv1a64(OFFSET, a), b) = fnv1a64(OFFSET, a ‖ b)`. It hashes, among others,
a snapshot's large build facts, the configuration hash and a trace's firmware hash. Rust: `fnv::fnv1a64`.

## FNV-1a-32 over bytes

The same over 32 bits, from `0x811C9DC5` with the prime `0x01000193`. It is the DCT-3 firmware id, over the image's
32-byte version window (`ngfxe-fw-mcu`'s `dct3`). Rust: `fnv::fnv1a32`. It is not
[the LST1 step fold](#the-lst1-step-fold), which uses the same constants differently.

## FNV-1a-64 over little-endian words

```text
fnv1a64_u32_le(h, v) = fnv1a64(h, [v & 0xFF, (v >> 8) & 0xFF, (v >> 16) & 0xFF, v >> 24])
fnv1a64_u16_le(h, v) = fnv1a64(h, [v & 0xFF, v >> 8])
```

The byte order is fixed, whatever the host's or the guest's. The 32-bit form checks a block the ARM translator made
off its thread (`ngfxe-xlat-arm`), each 16-bit code unit widened to a word. The 16-bit form is the DSP stand-in's
digest of a build's audio tables. Rust: `fnv::fnv1a64_u32_le`, `fnv::fnv1a64_u16_le`.

## The boot-guard fold

```text
boot_guard(pc, r[0..16], cpsr) =
    h := OFFSET
    h := fnv1a64(h, BE32(pc))
    for i in 0..16:  h := fnv1a64(h, BE32(r[i]))
    h := fnv1a64(h, BE32(cpsr))
```

Eighteen words, 72 bytes, each most significant byte first, taken before the step. `pc` is the address of the
instruction about to execute. `r[15]` is r15 as the core holds it. On the UPP's core that is the pipeline's value, not
`pc`, so the fold carries both. The TIKU's core has no pipeline, and its r15 is `pc`.

Pinned by `tests/golden/boot-guard.json`. `ngfxe run --fold-at` prints it. Rust: `fold::boot_guard`.

## The LST1 step fold

```text
lst1(r[0..15], cpsr) =
    h := 0x811C9DC5
    for k in 0..15:  h := (h × 0x01000193) ⊕ r[k]           32-bit
    h := (h × 0x01000193) ⊕ (cpsr & 0xF00000FF)
```

[LST1](lst1.md) is the ARM core's lockstep trace. Before each executed instruction it writes a 9-byte `S` record:
`'S'`, then `pc | T` (bit 0 set in Thumb state) and this fold, each a little-endian `u32`.

This fold is often called "FNV-1a-32", but it folds whole 32-bit words in FNV-1's order (multiply, then XOR) with
FNV's 32-bit basis and prime. `r[15]` is not folded. CPSR bits 8–27 are masked out. Rust: `fold::lst1`.

## The boot-order trace fold

```text
boot_order(records) =
    h := OFFSET
    for (addr, value, size, write) in records:          MMIO records only, in trace order
        h := fnv1a64(h, BE32(addr) ‖ BE32(value) ‖ [size, write ? 1 : 0])
```

Ten bytes per record, over DR4T. DR4T is a run's trace of its memory and memory-mapped I/O (MMIO) accesses. The
boot-order check (`trace::boot_order` in `ngfxe-emu-instruments`) matches an ordered list of accesses a boot must make.

The fold covers the trace's MMIO records from its start through the record that met the last expectation to be met,
never the whole file. An expectation never met does not end what the fold covers, but the next one is searched for
after any record it matched. With none met, the fold is `OFFSET`. Pinned by `tests/golden/boot-order-trace-fold.json`.
Rust: `fold::boot_order_record`, one record's step.

## The screen hash

```text
screen(rgb, cols, x, y, w, h) =
    v := OFFSET
    for r in y .. (u16)(y + h):                          u16 arithmetic: the bound wraps
        v := fnv1a64(v, rgb[3·(r·cols + x) .. 3·(r·cols + x) + 3·w])
```

The region's RGB888 bytes as a screenshot shows them, row by row, R G B per pixel. `cols` is the view's width. A
region whose `y + h` passes 65535 hashes no row and answers `OFFSET`. The region is checked against the buffer, not
the view's width. A row outside `rgb` makes the hash `None`. Pinned by the scenario goldens
(`tests/golden/scenarios/`). Rust: `fold::screen_hash`.

A scenario script names a region in the coordinates of the firmware's frame, the picture the phone draws. The engine
moves it to where the frame lies in the view before the fold: on the colour phones' glass, one pixel in.

## The big-endian halfword sum

```text
be16_sum(b₀…bₙ₋₁) = Σ (b₂ᵢ << 8 | b₂ᵢ₊₁)  for i in 0 .. ⌊n/2⌋      mod 2¹⁶
```

An odd last byte belongs to no halfword and is not summed. This is the arithmetic of the DCT-4 MCU checksum. Which
bytes it covers is `ngfxe-fw-mcu`'s rule (`checksum`): the closed interval from `0x100` to the last byte of the MCU
span. Rust: `sum::be16_sum`.

## The machine digest

```text
machine_digest(board) = fnv1a64(OFFSET, encoding(board))
```

The encoding writes every board value that reaches the machine, canonically, so only such a value moves the digest.
Connectors and a node's lights are not in it, but the power chip's light routing is.
[Phones as data](../architecture/phones-as-data.md#stable-ids-and-the-machine-digest) says what the digest covers and
where it is folded.

```text
encoding  = "md1" entry*                     the format, then the board's entries (the root record, unframed)
entry     = 0x01 key entry+ 0x02             a record: a struct, an enum's value, a list
          | 0x03 name                        an enum's value: the key its type declares ("lead3")
          | 0x04 key u64le                   an unsigned integer, whatever its width
          | 0x05 key (0x00 | 0x01)           a flag
          | 0x06 key u32le(n) byte{n}        text, UTF-8
key       = name | 0x00 u32le                a name the type's impl spells, or a list's position
name      = u8(n) byte{n}                    n from 1 to 255
```

`0x03 name` stands only inside a record. An enum under a field's key is a record holding its value. So an enum without
fields writes `01 key 03 name 02`, and an enum value with fields writes its fields after the `03 name`.

- Keys and order are each type's own: a struct's `digest_fields!` table, an enum's `digest_keys!` table, or a
  hand-written impl. A `digest_fields!` table gives each field and its key, in the table's order, then the fields it
  skips. A `digest_keys!` table gives each variant and its key.
- Keys are literals (`"asic-id"`), never Rust identifiers, so a rename writes the same bytes. A key once written is
  never reused for another meaning. A list's elements are keyed by their position, in order.
- Absence writes nothing. `None`, an empty slice, an unknown fact, and a record or a list with nothing present write
  no byte, not even their key. So a field added to a descriptor and absent from a board leaves the bytes as they were.
- What documents a value writes nothing: titles, a parts list's words, reference designators, evidence tags,
  citations, an unknown fact's reason. A fact with candidate values writes its chosen value only.
- A reference writes what it refers to. A descriptor that refers to another one it does not own (a link's far node, a
  derived clock's source) writes that one's id instead, as text. An enum variant carrying a struct writes its key, then
  the struct's entries in the same record.

A product folder's `machine-digests.tsv` pins its boards' digests, one `board<TAB>16 lower-case hex digits` line each,
with `#` for comments. An example is
`src/emulator/libs/phones/ngfxe-products-upp/src/products/rh20/machine-digests.tsv`.

The four reference boards are `rh20-0901`, `rh20-0910`, `rh20-0913` and `rm37`. Their recorded outputs keep their
configuration ids. For a board outside them, the pinned digest ends the configuration id as `#<16 hex digits>`.

With `NGFXE_RECORD_DIGESTS` set, `ngfxe-catalogue`'s test `tests/machine_digest.rs` prints each encoding as text. A
change to what the bytes mean is a new format, `md2`.

## Test vectors

| Fold | Input | Value |
|---|---|---|
| FNV-1a-64, bytes | `""` / `"a"` / `"foobar"` | `0xcbf29ce484222325` / `0xaf63dc4c8601ec8c` / `0x85944171f73967e8` |
| FNV-1a-32, bytes | `""` / `"a"` / `"foobar"` | `0x811c9dc5` / `0xe40c292c` / `0xbf9cf968` |
| FNV-1a-64, LE words | `0`, then `0x11223344`, each from `OFFSET` | `0x4d25767f9dce13f5`, `0x3c1b247411d7b2b5` |
| FNV-1a-64, LE halfwords | `[0x1122]` from `OFFSET` | `0x07cca307b494ea9c` |
| boot guard | `pc` 0, all registers 0, CPSR 0 | `0x3ecb33e15783bec5` |
| LST1 | all registers 0, CPSR 0 | `0x69691905` |
| boot order | one record: `0x06010000`, value 1, size 2, a write | `0xadc11e678a9deb8e` |
| BE16 sum | `12 34` / `FF FF 00 02` / `12 34 56` | `0x1234` / `0x0001` / `0x1234` |

The FNV rows are FNV's reference vectors.

`ngfxe-digest`'s `tests/fold_vectors.rs` holds more, over inputs from one 64-bit linear congruential generator. The
generator has the multiplier and increment of [PCG](https://www.pcg-random.org)'s 64-bit generator. From a seed `x`,
each byte first updates `x ← x × 6364136223846793005 + 1442695040888963407 (mod 2⁶⁴)` and then takes `x >> 56`. A
word is four such bytes, the first most significant.

The seeds:

| Seed | Fold |
|---|---|
| 1 | the byte fold (4,096 bytes) |
| 2 | the word fold |
| 3 | the boot guard |
| 4 | LST1 |
| 5 | the screen hash (a 16 × 12 frame) |
| 6 | the boot-order fold (100 records) |
| 7 | the halfword sum |
| 9 | the halfword fold |
