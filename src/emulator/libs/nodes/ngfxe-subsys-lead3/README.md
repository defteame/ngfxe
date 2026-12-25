<!-- SPDX-License-Identifier: MPL-2.0 -->

# ngfxe-subsys-lead3

The Lead3 DSP subsystem as nodes compose it: each DSP an agent and an instance of the node's fabric, the fabric's
shared stores and bank windows, and the DSP's bus generic over the node. Layer `subsystems`, between the models and the
nodes, `no_std`; it serves any node with Lead3 DSPs (the UPP node's one, the TIKU line's two). "The DSP subsystem" is
TI's name for the megacell and what serves it on the die.

- `agent`: a Lead3 core (`ngfxe-cpu-c55x`) as one of the node's DSP agents, behind its gate (hold, reset, clock,
  `IDLE`, power), with its interrupt inputs, local time and section.
- `fabric`, `instance`: the stores a node's masters share with its DSPs, laid out from the silicon's facts, the MCU's
  windows onto the banks, and each DSP's memory and I/O views over them.
- `bus`: the DSP's bus as functions a node calls from its own `C55xBus` (the TIKU node and the test kit's run-ahead
  node use it).
- `run`: the agent with what a node keeps beside it (a step observer, the translator, the waits' parks, the report).
- `ahead`: a DSP that runs ahead of its machine in a node of its own, on copies, its accesses recorded for the machine's
  node to make and compare; `peer` holds it for that node by turns on one thread, on a thread the host lends (`link`)
  or over a line to a page's second worker (`line`; `wire` packs the records, `pipe` is a line between two threads for
  the tests); `gain` tells whether it pays.
- `code`, `routes`, `rx`: the code ranges a processor must drop, the DSP's interrupt routes, and what the receive path
  hears with no network (the noise floor [S]).

The blocks a DSP reaches stay each node's, and this crate never reads a descriptor
([the descriptor rule](../../../../../docs/architecture/overview.md#descriptor-rule)). Without the feature `dsp-lle`
(a node's `dsp-lle` turns it on), `agent` is a stand-in and no core is compiled.

Design: [the Lead3 DSP](../../../../../docs/architecture/processors-and-dsp.md#the-lead3-dsp).
