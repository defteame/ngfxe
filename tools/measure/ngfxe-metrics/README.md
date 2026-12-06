<!-- SPDX-License-Identifier: MPL-2.0 -->

# ngfxe-metrics

The metric checker: every number ngfxe publishes has a rule, the rule is proved able to fail, and the number is measured
and judged. A native-only `dev` program, never shipped, which `cargo xtask metrics` starts and whose exit code it passes
on: 0 `PASS`, 1 `FAIL`, 2 `NO VERDICT` (something selected was not measured: never a pass) or a usage error, 3 a metric
that is malformed, cannot fail or cannot pass.

`cargo xtask metrics --self-test` (the fast tier) proves every rule and refuses its mutants and the negative fixtures;
`cargo xtask metrics --gate` (the default tier) measures the probe metrics over the corpus (`NGFXE_CORPUS`; a loud skip
without it) and records them in `target/validate/metrics.json`, never committed.

- `metric`, `rule`: a definition and its proof at load (every falsifier breaks the rule, every witness satisfies it);
  the rule language over the measurement `v`.
- `judge`, `cli`, `gate`, `self_test`: the measurement and the verdicts; the command line; the default tier's run; the
  self-test.
- `defs`, `negative`: ngfxe's metrics as code, each naming the build it measures; the fixtures that must be refused.
- `probes`: measurements over a corpus image, by the functions the tools and the emulator share.
