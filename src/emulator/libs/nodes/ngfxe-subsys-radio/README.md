<!-- SPDX-License-Identifier: MPL-2.0 -->

# ngfxe-subsys-radio

The radio's join as nodes compose it: the modem front end's windows and sequencers (the UPP's MFI) to the board's RF
die, the noise floor and, with a cell on the air, the cell's air and the world's network. Layer `subsystems`,
`no_std`; the WD2 node uses it, and the UPP's and TIKU's nodes, which hold joins of their own, can take it over.

- `join`: the join a node lends its parts to for one call (`Join`): the receive window's samples heard through the RF
  die's tune and gain, the sequencers' entries and their RF-bus writes, the transmit window's samples handed to the
  network's receiver on the uplink of the channel the die transmits on.
- `delay`: the receive chain's delay line (`RxDelay`), on a board whose RF die names a delay: a completed block reaches
  the front end's FIFO that much later. The UPP's node uses it too.
- `cell`: the cell's air (`CellAir`): the burst front end (`ngfxe-bts`), what the receiver hears of it and what the
  transmitter sends, each a section of the node's state, and the level's calibration [S].

It reads no descriptor ([the descriptor rule](../../../../../docs/architecture/overview.md#descriptor-rule)): the node
hands it its parts and plain facts.
