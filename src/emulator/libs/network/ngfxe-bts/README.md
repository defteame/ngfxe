<!-- SPDX-License-Identifier: MPL-2.0 -->

# ngfxe-bts

LLE mode's burst front end of the virtual network: a base station's scheduler that codes every channel onto bursts,
decodes the handset's, carries the far end's speech and puts the seeded air between them. Layer `radio`, `no_std`.

Here the network meets the phone at the radio interface. Each downlink burst goes out as the complex baseband samples
the phone's MFI hands its DSP, on the carrier and at the gain the firmware sets in the RF chip; the samples the DSP
transmits are heard by a reference receiver. The UPP node builds it in LLE mode with the network on, over the
network's unchanged engine (`ngfxe-vnet`'s `Vnet`, through `Engine`). HLE mode never builds it: its layer-1 model
takes the engine's blocks through `AirL2`.

- `Bts`: pushes every channel every block period, whether a handset listens or not (`Bts::advance`, `Bts::next_due`),
  and takes the handset's bursts as bits or as samples (`Bts::uplink`, `Bts::hear_uplink`).
- `schedule`, `access`, `speech`: 45.002's channel combinations, the access bursts, and the traffic channel's far end
  (`--net speech=`, `codec=`).
- `hear`, `uplink`: the downlink heard through the seeded channel (`--net ber=`, `seed=`), and the uplink of a handset
  that modulates its own bursts.
- `Network`: the port the assembly hands the node whose radio camps on the network, in either mode.
- `state`: the `net.air` section, saved beside `ngfxe-vnet`'s `net`.

`ngfxe-vnet`'s `tests/air_*.rs` test the scheduler, the air and the uplink against the network.

## Sources

Written from 3GPP TS 44.004, 44.018, 44.060, 45.002, 45.003, 45.004, 45.008 and 45.010.
