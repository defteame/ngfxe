<!-- SPDX-License-Identifier: MPL-2.0 -->

# AGENTS.md

For coding tools working in this repository. [CONTRIBUTING.md](CONTRIBUTING.md) holds the rules, and all of them
apply; [the architecture overview](docs/architecture/overview.md) holds the design. Two more:

1. When you run the gate (`cargo xtask validate`), report its last line as printed, and say what you did not run.
2. Several tools may work side by side in one checkout: use your own branch, worktree and target directory, and never
   stop a process you did not start.
