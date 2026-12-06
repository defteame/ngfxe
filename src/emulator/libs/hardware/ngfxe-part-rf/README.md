<!-- SPDX-License-Identifier: MPL-2.0 -->

# ngfxe-part-rf

The RF die on the UPP's RF control bus: the Helgo family's registers as the DSP's own code programs them through the
SCU. Layer `models-part`, `no_std`. In LLE mode the UPP node builds it from the board's `RfPart` and puts it behind the
SCU's RF-bus port and its reset line; HLE mode has no RF die.

- `helgo`: the die. It keeps what the code writes, answers the version field the code reads back, and derives the
  synthesiser's divider and frequency, the band, the ARFCN (3GPP TS 45.005) and the receiver's gain in dB. Section
  `rf.helgo`.
