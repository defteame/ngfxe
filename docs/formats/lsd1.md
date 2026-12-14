<!-- SPDX-License-Identifier: MPL-2.0 -->

# LSD1: the Lead3 DSP's instruction trace

An LSD1 file records what the [Lead3 DSP core](../architecture/processors-and-dsp.md) did, one record per step:

- the bundle it ran;
- the vector it entered;
- each data and I/O access with its value;
- the registers it changed;
- how the step ended.

LSD1 is for replaying a run on another implementation of the core and comparing the two. `ngfxe-cpu-c55x` writes and
reads it behind its feature `trace` (`src/emulator/libs/cpu/ngfxe-cpu-c55x/src/trace.rs`).

A trace holds firmware bytes (the program windows and the reads). So it is never committed or logged, and it is
written only outside a git work tree. Goldens over traces are hashes.

Values:

- All integers are little-endian.
- A program address is a 24-bit byte address, in a `u32`.
- A data address is a 23-bit word address, in a `u32`.
- A port is a 16-bit address, in a `u32`.

The registers are named as in TI's
[TMS320C55x DSP CPU Reference Guide (SPRU371F)](https://www.ti.com/lit/ug/spru371f/spru371f.pdf).

## The header

| Offset | Size | Field |
|---|---|---|
| 0 | 4 | magic `LSD1` (`4C 53 44 31`) |
| 4 | 2 | version: 1 |
| 6 | 2 | flags: 0 (reserved; ignored on read) |
| 8 | 1 | page model (`PageModel`): 0 TI's revision 2, 1 the Lead3's data page pointers (MDP) |
| 9 | 1 | status layout (`StatusLayout`): 0 TI's revision 2, 1 the Lead3's |
| 10 | 2 | `n`, the label's length in bytes |
| 12 | `n` | the label, UTF-8: the build and the run (`rh20-0408 boot`), never firmware content |
| 12 + `n` | 8 | the instructions the core had retired when the trace began |
| 20 + `n` | 2 | the register file's size: 80 |
| 22 + `n` | 640 | the register file when the trace began: 80 × `u64`, by id ([the register file](#the-register-file)) |

## The records

One record per step, in order:

| Size | Field |
|---|---|
| 1 | tag `0x01` |
| 1 | flags: bit 0 an entry, bit 1 a bundle, bit 2 a stop, bit 3 a vector fetch; bits 7–4 the outcome: 0 a bundle ran, 1 the core idles, 2 the core stopped |
| 9 | *if an entry*: the vector (`u8`; 0 the reset vector's fetch, else the interrupt taken), the pc it left (`u32`; for an interrupt, its return address), the vector record's first four bytes (the stack configuration and the handler's address) |
| 20 | *if a bundle*: its address (`u32`) and the 16 program bytes from it after the step (0 past mapped memory): the bundle and the head of the next instruction, which decides whether the two are a parallel pair |
| 4 | *if a stop*: the stopping instruction's address (`u32`) |
| 5 | *if a vector fetch*: the vector (`u8`) and the first four bytes of the vector record the bundle read: `INTR`'s or `TRAP`'s (the vector its `k5` names), or `RESET`'s (vector 0) |
| 2 | `a`, the number of accesses |
| 7 × `a` | each access: its kind (`u8`: 0 data read, 1 data write, 2 port read, 3 port write), address (`u32`) and value (`u16`), in bus order (a parallel pair's writes after both halves ran) |
| 1 | `r`, the number of registers changed |
| 9 × `r` | each: the register's id (`u8`, below 80) and its new value (`u64`) |

Each optional field is present exactly when its flag is set, in the table's order. Flags and outcome are independent.
A reader must not require a stop field on an outcome-2 record. Program fetches and memory-mapped registers are not
accesses. Register changes are against the state the previous record left (the header's, for the first).

A step is one call of `Lead3::step`:

1. a pending reset's vector fetch;
2. the boundary (an interrupt taken there is an entry);
3. then one bundle (an instruction, a parallel pair, or one iteration of a single repeat), unless the core idles.

An entry's step also runs the handler's first bundle. An idle step has no entry, bundle or access. In a machine's trace,
outcome 1 also marks a step whose bundle the bus stalled and the core undid, to run it again in the next step. That
record holds the bundle, any entry taken at its boundary and the accesses made before the stall. A request that rose at
a step's boundary is a bit of `LINES` (id 78) that is set after the step and clear before it.

## The trailer

The trailer is a tag `0xFF` and the number of records (`u64`). A reader stops there.

A reader refuses:

- another magic, version or register-file size;
- a field cut short or a missing trailer;
- an unknown tag, an access kind above 3 or an outcome above 2;
- a register id of 80 or more;
- a record count that disagrees.

It does not check the page model, the status layout or the label.

## The register file

Ids 0–63 are the debug port's registers in its order, 64–71 the other architectural registers, and 72–79 the hidden
state (a replay compares 72–76 and 79). Every value is zero-extended to 64 bits.

The numbering is the core's (`ngfxe_cpu_c55x`'s `regs`). The debug port's indices follow it up to CFCT (65), before
the port's DBIER0:DBIER1 (66).

| Ids | Registers |
|---|---|
| 0–3 | AC0–AC3 (40 bits) |
| 4–7 | T0–T3 |
| 8–15 | AR0–AR7 |
| 16–23 | AR0H–AR7H (revision 2's high parts; 0 on the Lead3) |
| 24–30 | CDP, CDPH, DP, DPH (the Lead3's MDP), MDP05, MDP67, PDP |
| 31–33 | SP, SSP, SPH |
| 34–36 | BK03, BK47, BKC |
| 37–41 | BSA01, BSA23, BSA45, BSA67, BSAC |
| 42–46 | TRN0, TRN1, BRC0, BRC1, BRS1 |
| 47–50 | RSA0, RSA1, REA0, REA1 (24 bits) |
| 51–52 | CSR, RPTC |
| 53–56 | IER0, IER1, IFR0, IFR1 |
| 57–58 | IVPD, IVPH |
| 59–62 | ST0_55 (with its DP field: bits 8–0 are DP's bits 15–7), ST1_55, ST2_55, ST3_55 |
| 63 | PC: the next bundle's address |
| 64–65 | RETA, CFCT |
| 66–68 | DBIER0, DBIER1, DBSTAT |
| 69–71 | XPC, the latch of MMR `0x37`, the latch of MMR `0x5C` |
| 72 | LOOPCTX: the loop context in CFCT's form (bit 7 a single repeat, bit 6 a conditional one, bits 3–0 the block-repeat code) |
| 73 | STACK: the stack configuration the reset vector chose (0 dual 16-bit with fast return, 1 dual with slow return, 2 one 32-bit stack) |
| 74 | STACKINIT: bit 0 SP, bit 1 SSP, each set once written since the hardware reset |
| 75 | IDLE: the core waits in `IDLE` |
| 76 | INTMWIN: the INTM values still in the pipeline. Bit `i` is 1 when the INTM value that interrupt acceptance will read at the (`i` + 1)-th boundary from now differs from INTM now; bit 0 is the next boundary |
| 77 | NMIPEND: an NMI request not yet taken |
| 78 | LINES: the interrupt inputs the last boundary sampled (bit `n`: vector `n`'s request) |
| 79 | XCC: a standalone conditional execution's verdict for the next bundle (0 none, 1 runs, 2 skipped, 3 its address phase only) |

## Replaying a trace

`tests/tests/c55x_replay.rs` replays traces on `ngfxe-c55x-ref`, an independent reference core. For each record it:

1. injects the reads (program bytes and data at words not yet written, a data read that differs from the core's last
   write there, the ports) and the interrupt lines that rose;
2. steps (twice for an entry);
3. compares the outcome, the registers and the writes.
