<!-- SPDX-License-Identifier: MPL-2.0 -->

# ngfxe-phonet

Pure codecs over byte buffers for the phone's wire formats. Layer `wire`, `no_std`.

- `fbus`: checksums, frames and acknowledgements, fragmentation in gnokii's and Gammu's dialects (they differ in two
  places), and a hardened byte-at-a-time receiver.
- `isi`: the ISI header that an FBUS frame and the DSP mailbox both carry.
- `text`: UCS-2 big-endian text and the text messages' packed alphabet, decoded one way for every reader.
- `fs`: the Phonet file system's messages (resource `0x6D`), by id and by path, with the result codes as text and the
  file's CRC.
- `pbk`, `sms`, `cal`: the contacts and call lists (`0x03`), the text messages (`0x14`), and the calendar with the to-do
  list and the notes (`0x13`), read into `ngfxe_media::personal`'s records.
- `sim`, `store`: what is on a SIM card, and the contacts in the memory of a phone that must not be asked for them, read
  into the same records.

The tools' Phonet requests are in `ngfxe-pc`.

## Sources

The framing's facts were read in two GPL-2.0 programs, [gnokii](https://github.com/pkot/gnokii)'s
`common/links/fbus.c` and [Gammu](https://github.com/gammu/gammu)'s `fbus2.c`, and are cited line by line [R];
nothing of either is copied. The tests compare the encoder with vectors derived from them and a published capture.
