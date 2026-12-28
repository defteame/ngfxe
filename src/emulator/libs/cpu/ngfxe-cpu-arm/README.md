<!-- SPDX-License-Identifier: MPL-2.0 -->

# ngfxe-cpu-arm

The ARM interpreters that run the phone's main processor: mGBA's ARM7TDMI with the DCT-4's differences, its quirks and
trace hooks, and an ARMv4T core written from the architecture manual with the TI925T's MMU and CP15. Layer `cores`,
`no_std`; the UPP and TIKU nodes run it as their MCU, and the translator's ARM front end (`ngfxe-xlat-arm`) is held to
it.

- `mgba`: `Arm7tdmi<V, B>`, every UPP phone's MCU (`Arm7tdmiBe32`, or `Arm7tdmiLe`), with its records, its tripwire,
  the LST1 trace ([the format](../../../../../docs/formats/lst1.md)) and the accelerators run-ahead uses; `step`
  allocates nothing.
- `arch`: `Arm<V, B>`, ARMv4T by the manual, with no pipeline and base-restored aborts, its instructions timed by the
  ARM9TDMI's cycles (`ngfxe-isa-arm`'s `arm9`) in eighths of a cycle; `Ti925tLe` is the TIKU line's TI925T, with its
  section MMU and CP15 (`mmu`, `cp`). A node can take the core between two instructions and set it again
  (`arch::mark`), the TI925T's whole but its TLB too (`arch::save`). A variant may state a regime lag
  (`CoreVariant::REGIME_LAG`): the instructions after a control-register write that moves the translation which still
  run as an ARM9TDMI's pipeline fetched them, under the old one. `Ti915tLe` is the 7610's TI915T: the TI925T's CP15
  with the die's own configuration (`Ti915tIds`: its identity, read on a retail unit; its TLB lockdown kept), the page
  MMU (`PageMmu`, ARMv4's two-level translation), and a regime lag of 2. `Ti925tPagesLe` is the OMAP1510's TI925T: the
  TI925T's CP15 with the page MMU, the same lag, and the time its caches and write buffer cost (`cache`: which lines are
  held, never what is in them).
- Shared by both: the physical bus `ArmBus` (`bus`), the variants (`CoreVariant`), the abort record (`abort`) and the
  registers, modes and vectors (`regs`).

## Tests

`tests/singlestep.rs` runs [SingleStepTests/ARM7TDMI](https://github.com/SingleStepTests/ARM7TDMI) (MIT, 45 files of
50,000 vectors, kept outside git: `NGFXE_SINGLESTEP` names them). The mGBA core must pass and fail exactly the vectors
mGBA's own core does, and the architecture core its own recorded results: both are in
[`tests/golden/singlestep/`](tests/golden/singlestep/). Without the dataset the test is a loud skip; it runs the first
2,000 vectors of each file, and the long tier all of them (`NGFXE_SINGLESTEP_MAX=0`). `cargo bench -p ngfxe-cpu-arm`
measures the core alone on a flat RAM bus.

## Credits

- [mGBA](https://mgba.io) by Jeffrey Pfau (MPL-2.0): the ARM7TDMI core's state and instruction handlers are a
  port of mGBA's `arm.c`, `isa-inlines.h`, `isa-arm.c` and `isa-thumb.c`; `src/mgba/cpu.rs`, `src/mgba/exec_arm.rs`
  and `src/mgba/exec_thumb.rs` keep mGBA's notice. The rest of the crate is ngfxe's own, written to behave as those
  handlers do. [NOTICE](../../../../../NOTICE) records the upstream commit.
- [QEMU](https://www.qemu.org) (GPL-2.0, read for its values only): the TI925T's CP15 identity and reset values
  are QEMU's TI925T model's [S] until TI's documents confirm them. The TI915T's identity was read on a phone [C:hw].

Design: [the ARM core](../../../../../docs/architecture/processors-and-dsp.md#the-arm-core).
