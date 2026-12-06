<!-- SPDX-License-Identifier: MPL-2.0 -->

# ngfxe-dsp-hle-mdi

The HLE: a fast stand-in for the DSP at the MDI mailbox, which answers the MCU as the DSP's program does. The DSP's
own code, run on ngfxe's Lead3 core (LLE mode), is every phone's default; the HLE is offered only for the DSP programs
it is checked against. It models GSM layer 1 (cell search, camping and paging, SDCCH and TCH, GPRS packet transfer)
and the DSP's servers: the sleep-clock calibration, tones, the MIDI player with the DSP's own synthesiser (Beatnik's
miniBAE as Nokia built it in), the speech functions and the audio chain. Layer `dsp`, `no_std`; it implements
`ngfxe-dsp`'s `MailboxModel`, and the UPP node holds it in its DSP slot. For LLE mode's `Shadow` it also runs as a
predictor beside the DSP's own code.

The radio goes through `ngfxe-um`'s `AirL2`. What the HLE does not model is the `dsp_l1` row of
[the known limitations](../../../../../docs/reference/known-limitations.md#the-table). Features: `fixture` (a song bank
made in code) and `trial` (the audio path's tap, for the `hle_audio` trial), both for tests and never shipped.

## The back doors

Where the HLE reaches past the hardware's paths, each a row of the known limitations: the API RAM, the bank peek, the
SSSR latch and the sleep port are this crate's (`backdoor::ALL`), the DSPMIF hook and the interrupts the UPP blocks'.
Converting one to its hardware path is a golden move.

| Back door | What | Here | The hardware path |
|---|---|---|---|
| API RAM | the API RAM read and written directly | `MdiPort` | the DSP's data view |
| bank peek | the songs in the shared bank and the audio tables in the DSP image, read through a peek of the MCU's view | `McuPeek` | the DSP's view of banks 2–8 |
| SSSR latch | the CTSI's system-select latch read through a pointer | `DspPorts::sys_select` | SSSR on RHEA |
| sleep port | the registered wake-up written through private calls into the sleep controller | `SleepPort` | RHEA `0x801C–0x801D`, `0x8020/0x8021` |
| DSPMIF hook | DSPMIF's hook reaching the mixer and the network clock | `dspmif_write` | the DSP's reset net, its own clock |
| interrupts | the DSP's interrupts `0x405`/`0x406` raised by the model itself | `Window`'s `raise_irqs` | `ngfxe-ip-upp`'s `MdiIrq` |

## Credits

- [Beatnik's miniBAE](https://github.com/heyigor/miniBAE) (BSD-3-Clause, Copyright (c) 2009 Beatnik, Inc): six
  tables of its `GenSynth.c`, which the DSP's program carries word for word [C], are in `src/synth/tables.rs` with
  miniBAE's notice and conditions. The rest of the synthesiser is written from the DSP's program as measured, with
  miniBAE's routine names as a guide.
- [nokia-dct3-re](https://github.com/bitplane/nokia-dct3-re) (bitplane, BSD-3-Clause) and
  [Noks](https://github.com/jmacato/Noks) (jmacato, MIT): the DCT-3 layer-1 messages they publish were hints about
  which message answers which while the stand-in was grown; every layout was confirmed in the DCT-4 firmware. Their
  stand-in for the DSP behind one seam, with [qosmo](https://github.com/bbaranoff/qosmo)'s (GPL-2.0-or-later), shaped
  the two DSP modes. No code of theirs is used.

Design: [LLE and HLE](../../../../../docs/architecture/processors-and-dsp.md#lle-and-hle).
