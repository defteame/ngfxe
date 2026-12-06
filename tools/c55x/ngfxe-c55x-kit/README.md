<!-- SPDX-License-Identifier: MPL-2.0 -->

# ngfxe-c55x-kit

The Lead3 DSP core under test: the adapter through which the N-version reference's differential drivers run the core,
and the DCT-4 die's DSP side on the core's bare bus. A `dev` crate, never shipped, which the core's own tests, the
trials and the lab take. It depends on the reference and on the core, and neither depends on it, so the reference
stays independent.

- The adapter implements `ngfxe-c55x-ref`'s `C55xUnderTest` for the core (`ngfxe-cpu-c55x`) and its decoder
  (`ngfxe-isa-c55x`): for the core's differential, fault and heavy tests, the trials' `c55x_*` suites, the image's
  decode census, the translator's synthetic lockstep, and the lab's `coverage`.
- `dct4`: the die's DSP side as the core's bare bus takes it (the boot window, the RAMs, the flash in place, the ports
  its firmware polls, each with its evidence) and the kernel call from a trampoline (`dct4::call`): for the core's
  firmware tests, the trials' bare boot, ISR and kernel runs, and the lab's `dsp-speed`.

It is a crate of its own so that the core's tests need neither a path into another package nor the trials, whose
machine every mutant would then rebuild. The test suites the drivers make up are listed in
[`ngfxe-cpu-c55x`'s README](../../../src/emulator/libs/cpu/ngfxe-cpu-c55x/README.md).
