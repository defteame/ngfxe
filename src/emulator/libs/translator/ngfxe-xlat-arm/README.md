<!-- SPDX-License-Identifier: MPL-2.0 -->

# ngfxe-xlat-arm

The translator's ARM front ends. The ARM7TDMI's: the UPP MCU's ARM and Thumb code turned into the engine's IR (`ngfxe-xlat`) a
block at a time, each instruction exactly as `ngfxe-cpu-arm`'s handler does it, registers, flags, cycles and counts
included, so a translated run leaves the machine as the interpreter would. Layer `translator`, `no_std`, no `unsafe`;
the UPP node and the TIKU node each run their guest (`mcu_xlat`: when a run may start, its budget, the code pages, the
landing).

- `guest`: `Arm7`, the guest ABI: mGBA's registers and a soft TLB over the MCU's memory, every access big-endian, and
  the lockstep's journal.
- `front`: blocks of ARM and Thumb instructions through static branches, and the forms left to the interpreter
  (exceptions, PSR writes, halfword or byte loads into R15 and the like).
- `dispatch`: blocks by pc and state, made when hot, here or on another worker (`copies`, `wire`), linked, never into
  a stop, and dropped when their code is written. One code over either guest (`guests`).
- `ti925t`: the second guest, the TI925T of TIKU's phones: its own `guest` (little-endian, no cycles or shifter leftovers)
  and `front`, each instruction as `ngfxe-cpu-arm`'s architecture core does it, making the same block type.
- `ti915t`: the third guest, the TI915T of WD2's phones: the TI925T's register file and front end over a larger memory,
  with the status forms its software runs often (`MRS` and `MSR` of the CPSR, the cache operations) translated and N and
  Z both set held.

Each instruction's side exit comes before it counts or writes, so a run always ends at an instruction boundary.

## Tests

`tests/singlestep.rs` runs [SingleStepTests/ARM7TDMI](https://github.com/SingleStepTests/ARM7TDMI)'s vectors (MIT,
kept outside git: `NGFXE_SINGLESTEP`) as one-instruction blocks against the interpreter, on the safe executor and on
the desktop one; the bench's `exact` command holds the journaled lockstep in the machine. `tests/singlestep_ti925t.rs`
runs the same vectors, and random code of many instructions, through the TI925T's front end, and as the TI915T's blocks
use it, against the architecture core.

## Credits

The instructions' behaviour is [mGBA](https://mgba.io)'s ARM7TDMI core's (MPL-2.0), as `ngfxe-cpu-arm` ports it; this
front end is new code, written to behave as those handlers do.

Design: [the code translator](../../../../../docs/architecture/processors-and-dsp.md#the-code-translator).
