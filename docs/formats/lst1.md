<!-- SPDX-License-Identifier: MPL-2.0 -->

# LST1: the ARM core's lockstep trace

An LST1 file records what the [ARM core](../architecture/processors-and-dsp.md) of a UPP phone did:

- the address space it started in and its registers;
- then, before each instruction, its address and a fold of its registers;
- every data access with its value;
- the registers after every event that is not an instruction (an interrupt's entry, an abort, a reset).

LST1 is for replaying a run on another implementation, which injects the reads and compares everything else.
`ngfxe run --lstrace FILE` writes one, `ngfxe trace replay` re-executes one on the core, and `ngfxe trace diff` finds
where two traces part. `ngfxe-cpu-arm` holds the writer, the streaming reader and the replayer
(`src/emulator/libs/cpu/ngfxe-cpu-arm/src/mgba/lst1.rs`).

The header carries the memory's bytes, and the reads carry firmware words. So a trace must never be committed or
logged, and it must be written only outside a git work tree. `ngfxe run` does not check where `FILE` is. Goldens over
traces are hashes.

All integers are little-endian `u32`s unless a field says otherwise. The state and banked words follow the register
layout of [mGBA](https://mgba.io)'s ARM7TDMI core, which `ngfxe-cpu-arm` ports.

## The header

| Offset | Size | Field |
|---|---|---|
| 0 | 4 | magic `LST1` (`4C 53 54 31`) |
| 4 | 4 | `n`, the number of regions |
| 8 | 44 × `n` + bytes | the regions, in order, each followed by its bytes when it carries them ([a region](#a-region)) |

The regions are followed by:

1. a `Z` record: the registers at the first recorded step;
2. a `B` record: the banked registers;
3. then the [records](#the-records), to the end of the file.

There is no trailer. A trace ends where its file ends, and a record cut short is an error.

### A region

| Offset | Size | Field |
|---|---|---|
| 0 | 4 | `base`, its first address |
| 4 | 4 | `size` |
| 8 | 4 | `kind`: 0 nothing decodes it, 1 RAM, 2 ROM (a write is dropped), 3 flash (a backing and a command state machine that takes the writes), 4 a device (it answers the reads, even where the region has a backing) |
| 12 | 4 | `exec_ok`: 1 when the CPU may fetch here (a fetch also needs a backing) |
| 16 | 4 | `alias_delta`, an `i32`: an alias's distance to its target; 0 for a region that is no alias |
| 20 | 4 | `has_bytes`: 1 when its bytes follow |
| 24 | 4 | `writable`: 1 when stores land |
| 28 | 16 | its name, UTF-8, NUL-padded (at most 15 bytes are kept) |
| 44 | `size` | *if `has_bytes`*: its bytes at the trace's start, as the address space stores them |

A region carries its bytes when it has a backing of its own. An alias never does (its target carries them). An address
is inside a region when `addr − base < size`, modulo 2³².

## The records

Each record starts with its tag, one ASCII byte:

| Tag | Size | Fields | Written |
|---|---|---|---|
| `S` | 9 | `pc \| T`, the fold | before each executed instruction: its address with bit 0 set in Thumb state, and [the step fold](hash-folds.md#the-lst1-step-fold) of r0–r14 and the CPSR |
| `R`, `W` | 10 | size (`u8`: 1, 2 or 4), address, value | after the instruction's `S`, one per data read or write it made, in bus order; a write's value is the bytes it wrote |
| `H` | 10 | size (`u8`: 1), address, the byte (in a `u32`) | a byte the harness wrote on the boot ROM's behalf |
| `Z` | 77 | [the state](#the-state) | once, after the header |
| `I`, `F` | 77 | the state | after an IRQ's or an FIQ's entry |
| `Q` | 77 | the state, then a `B` record | after a CPU reset |
| `A` | 77 | the state, then a `B` record | after the data abort the instruction before took (after its `R` and `W` records) |
| `P` | 77 | the state | a prefetch abort taken in place of an instruction: no `S` before it |
| `B` | 197 | [the banked registers](#the-banked-registers) | after `Z`, `Q` and `A` |

A reader refuses another magic, a record cut short and a tag the table lacks. A replay also refuses a record where the
format has none of its kind: a `Z` after the start, a `B` after no event, a data record outside a step.

### The state

Nineteen words:

- r0–r14 as the current mode sees them;
- the next instruction's address with bit 0 set in Thumb state;
- the CPSR;
- the current mode's SPSR;
- the core's raw r15 (the pipeline's value, which leads the next instruction by one instruction's width).

### The banked registers

Forty-nine words:

- the six banks' registers, 7 words a bank: r13, r14, then r8–r12, the last five kept for the User and FIQ banks only;
- then the six banks' SPSRs in the same order;
- then the privilege mode whose registers are current.

The banks are in the order none (User and System), FIQ, IRQ, Supervisor, Abort, Undefined.

## Replaying a trace

The replayer starts from `Z` and `B`, with the pipeline refilled from the header's memory. It injects every data read
from the trace and compares everything else the core produces with the trace as bytes:

- each `S` record;
- each data record (a write's value included);
- the state (and the banked registers) after every event.

An address that no region of the header decodes is refused, so the core takes the data abort itself. An address in a
window the caller names as decoded but silent (the UPP's OSMO trace window) is not refused.

Fetches read the header's memory, kept current by the core's own writes and the harness's bytes. A device region and a
read-only one keep their bytes. The header carries no wait states, so the replayer charges none.
