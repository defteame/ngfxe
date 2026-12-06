<!-- SPDX-License-Identifier: MPL-2.0 -->

# ngfxe-um

The radio boundary between the handset and the network: `AirL2`, the air interface at layer 2, and below it the
bursts, the samples' format, the GMSK modem and the level model. Layer `radio`, `no_std`.

The network meets the phone at one of two levels. In LLE mode it is the radio interface: the burst front end
(`ngfxe-bts`) sends each downlink burst as the complex baseband samples the phone's MFI hands its DSP, on the carrier
and at the gain the firmware sets in the RF chip, and hears the samples the DSP transmits; the phone's own DSP code
modulates, demodulates and decodes them. In HLE mode a model (`ngfxe-dsp-hle-mdi`) replaces the DSP's layer 1 and
exchanges 23-octet layer-2 blocks with the virtual network (`ngfxe-vnet`) through `AirL2`. Either way the firmware's
protocol stack above layer 1 runs unchanged.

- `AirL2`: one 23-octet block per logical-channel block period, a PDCH's radio blocks in CS-1 to CS-4
  (`AirL2::pdch_dl`, `AirL2::pdch_ul`), the FCCH and SCH a receiver synchronises on, and the access burst. The network
  owns the frame clock (`AirL2::clock`), as a base station does; with `--net off` the DSP has no antenna.
- `burst` (`AirBurst`) and `iq` (`Iq`, `IqFormat`): a burst per ARFCN, timeslot and frame, and baseband samples.
- `modem`: the GMSK modulator in fixed point, a seeded noisy channel, and the reference receiver.
- `level` and `fixed`: what a receiver measures of a burst's power (RXLEV), and the integer mathematics under them.

## Sources

Written from 3GPP TS 45.002, 45.003, 45.004 and 45.008.
