<!-- SPDX-License-Identifier: MPL-2.0 -->

# ngfxe-part-sim

The SIM: the ISO 7816-3 card seam and the built-in GSM 11.11 test card. Layer `models-part`, `no_std`; the UPP and
TIKU nodes put the card behind their SIM UART (`ngfxe-ip-upp`'s SIMIF, through its `SimContacts` port), and the
assembly's configuration names the holder `--sim` fills.

- `SimCard` (`card`): the T=0 character engine in front of an `ApduBackend`; its `sim.card` section.
- `MiniSim` (`minisim`): the built-in test card behind the engine; its `sim.minisim` section, and what a kept phone
  keeps of the card between sessions (`MiniSim::kept`, `MiniSim::lay`). A board's description may ask for a longer
  phone book. The plain card's section loads onto the full one.
- `minisim::codes`: the codes of the full card (`--sim full`), as GSM 11.11 states them: PIN and PIN2 verified, changed,
  blocked and unblocked, the request for the PIN, the files' access conditions, fixed dialling. The codes are made up.
- `Holder`: what the phone's holder holds (`--sim`: the plain or the full built-in card, each with a PIN or without, or
  none).

## Latent defects, kept as they are

Fixing any is a golden move. The third is not there on the full card.

- PPS: PCK is never verified; a reserved F or D in TA1 gives 372.
- Case 2: data is sent only with `90 00`; missing bytes up to P3 are `FF`.
- VERIFY CHV ignores whether CHV1 is enabled (disabled, the PIN is eight `FF`); CHV2 is always accepted; there is no
  retry counter.
- GET RESPONSE with P3 = 0 returns no data (GSM 11.11 reads it as 256).
- READ RECORD in another mode re-reads the last record; UPDATE RECORD's next and previous use the last record and do
  not move it; UPDATE BINARY checks neither the file's structure nor its access conditions.
- STATUS pads past 22 bytes with zeros; the pending response keeps stale bytes (saved whole).
- A PIN longer than eight digits is refused after the card is built.
