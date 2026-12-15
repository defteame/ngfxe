<!-- SPDX-License-Identifier: MPL-2.0 -->

# ngfxe-vnet

The virtual GSM network: one cell and enough BSC, MSC, SMSC and SGSN behind it for a phone to camp, register, send and
receive text messages, make and take calls and attach to GPRS, with the host script's API. Layer `world`, `no_std`.
The assembly builds it beside the phone and hands the node whose radio camps on it one port (`ngfxe-bts`'s `Network`,
which `Vnet` implements); no node names this crate.

The phone reaches it as a real phone reaches a base station: in LLE mode through `ngfxe-bts`'s bursts, in HLE mode
through `ngfxe_um::AirL2` ([the radio boundary](../ngfxe-um/README.md)). Nothing of the network differs between the
two modes.

- `Vnet`: the network, behind `ngfxe_um::AirL2` (`--net` sets the cell's fields; `--net off` takes it off the air).
  Its clock advances only through `AirL2::clock`, and the session's network pump (`Vnet::pump`) fires the host
  script's events (`--sms-in`, `--call-in`, `--hangup`, `--settings-in`).
- `gprs`: with `gprs=1`, RLC/MAC on a PDCH, the SGSN (LLC, GMM) and the user plane to the operator's IP network
  (`ngfxe-ipnet`).
- `ota`: with the operator's internet on, its internet, MMS and push-to-talk settings and the MMSC's notifications,
  pushed over SMS in the form each phone takes (the session says which: `Handset`). The 6610i, the 7250i, the 3100 and
  the 8310 take the OTA settings format, the 6220, the 3220 and the 5140 OMA client provisioning [C].
- `farend`: what a call's far end plays by its number (the echo test, music on hold), from the built-in sounds.
- `operator`, `sections`, `handset`: the operator's services as the host reaches them; the network's sections (`net`
  and, with their options, `net.ota`, `net.ip`, `net.inet`, `net.poc`, `net.mms` and `net.relay`); the port the node
  holds.

A change to the `net` section's layout takes a new version and moves the schema goldens (`tests/golden/schema/`). The
cell has no handover, frequency hopping or ciphering.

## Sources

Written from 3GPP's specifications: TS 45.002 (the cell's channel combinations), 44.018 (RR), 24.008 (MM, CC, GMM,
SM), 24.011 and 23.040 (SMS), 44.060 (RLC/MAC) and 44.064 (LLC); the settings it pushes from Ericsson and Nokia's
Over The Air Settings Specification 7.0 and the WAP Forum's and OMA's provisioning specifications (WAP-192 WBXML,
WAP-230 WSP, WAP-259 WDP, OMA client provisioning).
