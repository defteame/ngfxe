<!-- SPDX-License-Identifier: MPL-2.0 -->

# ngfxe-part-rf

The RF die on the UPP's RF control bus: the transceiver's registers as the DSP's own code programs them through the
SCU. Layer `models-part`, `no_std`. In LLE mode the UPP node builds the model the board's `RfPart` names and puts it
behind the SCU's RF-bus port and its reset line; HLE mode has no RF die.

- `die`: the seam, `RfDie`, one type over the models: the frames, the reset, the carrier each path is tuned to and the
  receiver's gain. A board's part names its model by key (`MODEL_KEYS`).
- `band`: the GSM band plan the models share (3GPP TS 45.005): the bands, each channel's frequency and back.
- `helgo`: the Helgo family. It keeps what the code writes, answers the version field the code reads back, and derives
  the synthesiser's divider and frequency, the band, the ARFCN and the receiver's gain in dB. Section `rf.helgo`.
- `mjoelner`: the Mjoelner (PMB3346, RH-19's N601; the PMB3347 is taken as the same). It keeps what the code writes,
  answers the measurement the code reads, and derives the synthesiser's divider and frequency, the band, the receive
  and transmit channels and the receiver's gain in dB. Section `rf.mjoelner`.
