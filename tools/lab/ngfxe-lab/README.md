<!-- SPDX-License-Identifier: MPL-2.0 -->

# ngfxe-lab

The lab: instruments that read the machine and its DSP, run by hand beside the gates: measurements, the translator's
tools over recorded worlds, and the maker of those worlds. A native-only `dev` program, never shipped. The gate builds
and lints it, but it is never a gate's trial: what an instrument prints is a finding, not a verdict.

Run it with `cargo run --release -p ngfxe-lab -- COMMAND …`; a speed measurement belongs on a quiet machine.

- `speed`, `dsp-speed`: the machine against the DSP core alone over the same instructions; the core's time per
  instruction on its bare harness.
- `receive`, `rf-traffic`, `mdi`: experiments: the DSP's receive path at the noise floor; the RF front end's register
  traffic; the MDI's interrupts.
- `gprs`, `soak`, `sound`: beside the trials `lle_gprs`, `lle_soak` and `lle_sound`: GPRS through the DSP's own code; the
  DSP-only batch and its cadence; the audio chain after the synthesiser.
- `coverage`: the DSP core's coverage table, by row of SPRU375G's Table 6-1 and by delta row.
- `worlds`: the recorded worlds the translator's gates replay, written to the cache (`cargo xtask xlat-web worlds` runs
  it).
- `xlat …`: the translator over a world: replays, the interleaved A/B, a block entry's cost, the hot blocks' code.

The instruments run as `libtest-mimic` trials: a filter picks a build or a kind, `--list` lists them, at most
`NGFXE_JOBS` run at once, and a build without its die is listed as absent. They share the trials' build table, rigs and
knobs (`ngfxe-tests`). A world is LLE mode's machine on a tested build's die, run to a stretch of a class with the
DSP recorded in LSD1 and turned into the translator's replay input; worlds hold the DSP's code and data, so they live
outside the repository.
