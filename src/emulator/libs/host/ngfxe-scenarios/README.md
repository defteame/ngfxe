<!-- SPDX-License-Identifier: MPL-2.0 -->

# ngfxe-scenarios

The scenario tiers: each run of a build, a scripted user and checkpoints (`tests/scenarios/`) is judged against its
golden screen hashes (`tests/golden/scenarios/`), never a stored image. `ngfxe scenario run|record|accept|list|compare`
is its command. `--defs tests/scenarios/<family>` runs a family's own, one in no default bundle.

Layer `host-adapters`, native only: it starts `ngfxe run` processes and reads and writes files. It sits below the
program ([the leaves' rule](../../../../../docs/architecture/overview.md#leaves-rule)), so the A/B (`ngfxe-parity`) and
the tests in `tests/` use its definitions, golden and jobs without the command line.
