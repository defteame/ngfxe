<!-- SPDX-License-Identifier: MPL-2.0 -->

# ngfxe-part-audio

The guest-time audio mixer that every sound source feeds, and the microphone. Layer `models-part`, `no_std`; the UPP
and TIKU nodes own them, and sound sources reach the mixer through signal ports
([ports](../../../../../docs/architecture/machine.md#ports)).

- `Audio` (`mixer`): one mono 16 kHz stream in guest time, with its `audio` section.
- `aic23b`: a stereo codec beside an application processor: its registers, what it plays, and its line inputs through
  the bypass.
- `Mic`: what the phone hears, a sound or a live stream the host supplies, at 8 kHz for the DSP's speech server; not in
  a snapshot.
