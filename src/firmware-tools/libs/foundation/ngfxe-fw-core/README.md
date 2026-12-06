<!-- SPDX-License-Identifier: MPL-2.0 -->

# ngfxe-fw-core

The firmware tools' vocabulary: formats and containers, probes, outcomes, diagnostics, privacy classes, the operation
context and the bounded reads every reader makes. The lowest `fw-foundation` library (`no_std`; no parsing, serde or
host access); every tools crate but `ngfxe-fw-proto` builds on it. Its tests are unit tests beside the modules.
