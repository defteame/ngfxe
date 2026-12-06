<!-- SPDX-License-Identifier: MPL-2.0 -->

# ngfxe-emu-instruments

The emulator's observers: the poll detector, landmarks, probes, boot-guard folds, DR4T traces and the coverage table.
Layer `instruments`, `no_std`. Each instrument is a plain, host-free value that a node calls at its place in
[the step](../../../../../docs/architecture/machine.md#the-step). They serve `--trace`, `--fold-at`, `--mmio-log`,
`--watch`, `--pc-hist`, `--coverage`, `--swi-log`, the flash check and `ngfxe trace diff`. `RunKnobs` carries a run's
choices to every node
([an option, from flag to node](../../../../../docs/architecture/machine.md#an-option-from-flag-to-node)).

The ARM core's LST1 trace is in `ngfxe-cpu-arm`; the hash folds are in `ngfxe-digest`.

## Credits

The differential tracer's design follows [nokia-dct3-emulator](https://github.com/djr-747/nokia-dct3-emulator)'s, by
djr-747 (GPL-2.0): the idea only, no code.
