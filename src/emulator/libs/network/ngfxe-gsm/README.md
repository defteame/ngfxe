<!-- SPDX-License-Identifier: MPL-2.0 -->

# ngfxe-gsm

Pure 3GPP codecs for GSM and GPRS, from the layer-3 messages down to 45.003's channel coding and 45.002's bursts.
Layer `radio`, `no_std`. The virtual network (`ngfxe-vnet`), the burst front end (`ngfxe-bts`), the radio boundary
(`ngfxe-um`) and the HLE's layer 1 (`ngfxe-dsp-hle-mdi`) all build on it, so they agree on every block.

- Signalling: `tdma`, `band`, `ie`, `csn1`, `lapdm` (the network side of one link, saved in the network's `net`
  section), `sms`, `llc`, `rlcmac` and `l3`.
- GPRS user plane: `sm` (session management and its protocol configuration options) and `sndcp`.
- LLE mode: `coding` (encoders and hard-decision decoders for every channel the network uses) and `burst` (bursts and
  training sequences). The interleavers' state is saved in the burst front end's `net.air` section.

Every encoder is byte-exact, padding included, and keeps the quirks a saved buffer can show (a string written into a
fixed buffer leaves the bytes after its NUL).

## Sources

Written from the 3GPP specifications, each module citing its clauses: TS 23.003, 23.038, 23.040, 24.007, 24.008,
24.011, 26.090, 29.061, 44.004, 44.006, 44.018, 44.060, 44.064, 44.065, 45.002, 45.003, 45.005, 45.009, 45.010,
46.010 and 46.060; the PPP options from RFC 1332, 1334, 1661, 1877 and 1994.
