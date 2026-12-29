<!-- SPDX-License-Identifier: MPL-2.0 -->

# The sound

What the host hears of a phone, and how loud. The machine's other parts are on [the machine](machine.md) page.

## One stream

A node gives the host one 16 kHz stream in guest time, its mixer (`ngfxe-part-audio`'s `Audio`, with its `audio`
section). It is mono but for the phones under [Two channels](#two-channels). The guest never reads it. The runner
renders it every 10 ms and at a run's end, and `--audio-out` writes it to a WAV file.

Its sources on a UPP phone:

| Source | What feeds it |
|---|---|
| `dsp` | In LLE mode, the codec interface's words (`ngfxe-ip-upp`'s `uif::codec`), a clip a frame. With the stand-in, its tones and clips. A call's far end where ngfxe plays it itself. |
| `dsp-midi` | The stand-in's MIDI synthesiser. |
| `buzzer` | The UEM's buzzer driver (the 8310), and the FM station. |

The WD2 node has one source, its codec interface. The TIKU node has two, its codec interface and the FM station.

## Two channels

The 6230's DSP writes pairs, and its UEMEK has two converters and two headset outputs, HF and HFR. Its node keeps two
mixers: one of the channels' mean, one of half their difference. It gives the host left and right, the mean more and
less that half. The difference plays only while the companion sends two channels out: both converters on, both
headset outputs selected, the loudspeaker's amplifier off (`Uem::stereo_out`; `Uem::fm_stereo` for the station, which
needs no converter). On any other way out left and right are the same, sample for sample.

On the 6220, the 6610i, the 7250i and the 5140 the DSP's sound is one channel, and only the FM radio has two. The
receiver's left and right reach the headset without the DSP: through the LM4855, the amplifier of the headset and the
loudspeaker, on the first three, and through the UEMEK on the 5140. With the accessory line fitted (`--fit pop-port=`,
as the apps make a phone) their node keeps the second mixer too, for the station alone (`ngfxe-node-upp`'s `headset`).
Its difference plays while the station is broadcast in stereo, the phone has not told the receiver to give mono, and the
amplifier has the receiver's pair on the headset's outputs (`Lm4855::paths`; on the 5140 `Uem::fm_stereo`).

On the 7710 the receiver is on the modem's board, and its two outputs go to the line inputs of the application engine's
codec. A link between the nodes carries no samples: it brings a word at each change, which names the station and the
channel on the wire (`ngfxe-part-wireless`'s `outputs`). The application engine's node makes the sound from the word and
the time. It lays it over its own as the codec's bypass and the amplifier behind it stood at each sample
(`ngfxe-node-omap1`'s `line`). The phone's volume is the line inputs' [C:run], and its mute the receiver's own. Its
software tells the receiver to give mono, for it takes the headset as one with a single channel [C:run].

The session keeps the mean and the difference apart. The mean alone is what a frontend with one channel plays and what
`--audio-out` writes. An app gets the difference beside it only while there is one, so a phone in mono costs what it
did. In the browser such a chunk has two channels in its header, and the desktop app's ring always holds both.

## The way out on the phone

On the phone, the DSP's words reach the companion's converter and then one amplifier and an output select:

- the UEM family (UEM 4.4, UEMK, UEMK_EDGE): `AudioCtrlR`'s `GainCtrl`, 0 to -30 dB in 2 dB steps, then EAR, HF or
  XEAR [C:fw: Phoenix's "UEM Audio" help];
- the UEMEK: a left attenuator, 0 to -50 dB in 2 dB steps, before EAR, HF or XEAR; or its own loudspeaker amplifier,
  -40 to +6 dB in 2 dB steps [C:fw: Phoenix's BB4.5 audio routing for the UEME]. That they sit in its second device's
  registers 0x15 to 0x17 is [D]: each field the firmware writes sits where the tool puts the field of that name, and
  moves as the name says [C:run]. No document names the registers.

The earpiece hangs on EAR. The loudspeaker hangs on XEAR, HF or the UEMEK's amplifier, often through an amplifier of
its own with a fixed gain (the LM4855's 12 dB on the 6220, 6610i and 7250i; an LM4890 on the 3100; an LM4667 on the
5140). The firmware writes the companion's code for each sound: a ringing tone at its ringing volume, key tones at
theirs, a call at the call's volume.

## The level

The node plays each sound at the gain the phone's own code gives it, against the code the phone writes for that
sound at its defaults (`ngfxe-pmic-uem`'s `level`):

1. The companion's registers say where the sound goes now: the output, whether the microphone's converter is on (a
   call), and the amplifier's code (`Uem::sound_out`).
2. The board names, for each of its sounds, that way out and code at the sound's default setting: its volume
   references (`UemSetup::volume`), read from the firmware's writes at its defaults [C:run]. A ringing tone, key
   tones and a call each have one, apart by their output or by the microphone.
3. The sound plays at the difference of the two codes' gains, from the part's table (`level::volume_q16`). At the
   default it plays as its words come, sample for sample.

A sound with no setting of its own (the start-up tune, a ringing tone's lead-in, the tone at a call's end) plays by its
code against the reference of its way out. A way out with no reference, and a board with none, play as the words come.

Where the gain applies:

- in LLE mode, to each codec clip, at the codes when the clip goes to the mixer. A call's far end comes through the
  codec too;
- with the stand-in, to its two sources as the mixer renders them, at the codes of each render (every 10 ms), so a
  tone or a note already sounding follows the volume. The firmware often starts a tone and then writes its code, so
  the level cannot be taken when the tone starts. A call's far end that ngfxe plays itself is on the `dsp` source;
- on the TIKU and WD2 nodes, to their codec clips. A clip is silent while no output leads to an ear. The 6230 switches
  every output off at a sound's end. The WD2 phones switch only the loudspeaker off and leave the headset's output
  selected, which leads nowhere with no headset in. All their DSPs write the rest of a sound some 50 ms longer.

The fixed stages after an output are left out. They multiply a sound at its default and at any other volume alike, so
the difference is the companion's alone. The earpiece and the loudspeaker themselves are not modelled. How loud one is
against the other cannot be read from the codes: they set two amplifiers in front of two different parts. A board may
say how far below its other outputs its earpiece is heard (`UemSetup::earpiece_below_db`). The three boards that do take
6 dB, chosen so that a call on the loudspeaker stands out [S]; on the others both play alike.

The references are the board's. A build that writes another code at a default (the 6020's 03.52 opens a call 12 dB
above its 05.22) plays by that code against them. They are not in the machine digest: they change no die or
snapshot, and the guest never sees the level.

## The microphone

The host gives one microphone sound: a file, the built-in phrase or a live microphone. Each codec frame's word is that
sound's sample through the companion's microphone path (`Uem::codec_control`, `uif::codec::mic_word`): the input the
phone selects, and its amplifier's gain in 1.5 dB steps.

- MIC1 is the phone's own microphone. MIC2 is a headset's, and hears nothing while none is plugged in. MIC3 is the FM
  receiver's input on the phones that have one, and no microphone there.
- The phone listens while the microphone's converter is on with one of its microphones selected
  (`Uem::microphone_on`), and a live microphone is asked for then. With the radio on the loudspeaker the converter is
  on too, for MIC3: nobody is asked. The 1600 has its own microphone on MIC3, at that input's higher gain.
- A board may name the gain its phone gives its own microphone in a call (`UemSetup::mic_gain`). At that gain the
  host's sound goes in as it comes, and at any other it is as much louder or softer. A headset's microphone gives a
  smaller signal and the phone gives it more gain; that difference is heard here, for the host's sound is the same.
- The 6230 takes a call and a voice memo at gain 15, and a video clip at 9 and less for a loud voice [C:run]. The host's
  sound is as near as ever, so its board names the clip's gain too (`MicGain::clip`): at 9 a clip is made of the sound
  as it comes [S]. Only for a clip does the phone run its own microphone with no output selected. A call on the
  loudspeaker, at 9 as well, is sent as much more softly. A headset's microphone is at 15 in a clip too.
- Without that fact the gain counts from the UEM's own reference, whichever input is selected.

## The buzzer and the radio

The 8310 rings through its buzzer. Its level is the pulse width the firmware sets (`BPWMR`), and its sound the
buzzer's response (`BuzzerPart`).

The FM station follows the early UEM's radio route on the 8310 and the 2300, at the gains of that route's two
amplifiers (`Uem::fm_gain`). To a headset on the 6230 it plays by the code of the way out it takes, as the codec's
sounds do.

To a headset, the 6230, the 6220, the 6610i, the 7250i and the 5140 use the receiver's own input or the LM4855. To the
loudspeaker their software sends it another way: the receiver's sound comes in at the third microphone pair and
crosses the chip's converters to the output, past the DSP (`Uem::mic3_to_loudspeaker`). The volume keys then set two
amplifiers, the microphone path's second one, 1.5 dB a code, and the output's, 2 dB a code: on the four UPP phones both
at once, 3.5 dB a press, on the 6230 one after the other. The board names both codes where the radio starts, and how far
below its file a station plays there (`UemSetup::radio`):

- the 6220, the 6610i and the 7250i start at the fourth of ten volumes, 21 dB under the loudest. There a station plays
  12 dB below its file, so the loudest is 9 dB above it, and under 1 % of its samples are cut at full scale [S];
- the 5140 starts at the loudest, which plays the file as it is [S];
- the 6230 starts at the fourth of ten volumes, which plays the file as it is [S]. Two presses up add 2 dB each and the
  last four 1.5 dB each, so the loudest is 10 dB above the file, and under 1 % of the samples are cut, measured on
  music, which is all the built-in stations play.

To a headset the volume keys set one amplifier. On the 5140 it is the UEMEK's attenuator, 2 dB a code, and the board
names its code as above: the phone starts at the loudest, which plays the file as it is. On the other three it is the
LM4855, 1.5 dB a step (`HeadsetAmp::radio_q16`). They start at step 12 of its 32, the fourth of ten volumes and 24 dB
under the loudest, and a station plays 12 dB below its file there as well: four presses up it plays as the file is, and
at the loudest 1 to 3.5 % of the music's samples are cut [S]. The amplifier comes with the accessory line. Without the
line these three play the station as its file at every volume.

A headset that has no name gets more from two of the phones' software, and the station follows [C:run]. The 5140 sets
one code less at each volume, 2 dB louder. The 6220's 04.08 sets five steps more, 7.5 dB louder, up to the amplifier's
last: at its loudest 6 to 10 % of the music's samples are cut.
