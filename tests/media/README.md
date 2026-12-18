<!-- SPDX-License-Identifier: MPL-2.0 -->

# The trials' media files

Files a trial puts on a phone, made here for the trial: no one else's work is in them.

| File | Bytes | SHA-256 | What it is |
|---|---|---|---|
| `tone660-info.mp3` | 12,407 | `708f2bfd943daedbcfb95857ebefb7c38799b65d8f555770662e471c3bc2c9f4` | a 4 s sine of 660 Hz, MPEG-2 Layer III at 22.05 kHz, mono, 24 kbit/s; its first frame an Info frame with the audio's header flags |
| `tone660.aac` | 9,781 | `79fe9007c4e2019d2ed3d8d69a0ffce028c328af184f55c74ea5d06b78debf4a` | a 3 s sine of 660 Hz, AAC-LC in ADTS frames at 22.05 kHz, mono, 24 kbit/s |
| `clip660.3gp` | 8,423 | `2c37cd27fb224cf06e05061402c419b3e170ba9f5d30925f72c9cd5828147a5c` | a 3 s clip of one colour (magenta), H.263 at 128 x 96 and 15 frames a second, with a sine of 660 Hz in AMR-NB at 12.2 kbit/s, in 3GP |
| `rt-heavy.mid` | 31,066 | `f3f00a93b091ac133851f6dafbddf2a6d419d428302cf7cee1ba16dc6c044e9f` | the real-time suite's heaviest tune: MIDI type 1, 16 channels, a four-note chord and a run of sixteenths on every melodic channel each beat, drums, bends and controllers; 32 beats at 150 a minute |
| `rt-sp.mid` | 307 | `1891feb577b87ac5cd9a6274b602a9d6d2048b691d8619287229263297671ca3` | an SP-MIDI tune: its maximum instantaneous polyphony message, then a scale on two channels, 16 beats at 120 |
| `rt-tone.amr` | 12,838 | `7dc066adc28c2c784dbc09c8f36f2b0ec4d45d7b0cd0f04d8fc24dcf5f9a8c3c` | 8 s of two chords and a whistle, AMR-NB at 12.2 kbit/s |
| `rt-640x480.jpg` | 31,361 | `c05a48c0d8d1925cb0a7d821cb2b1525622da32bb76079c920e73ba266cb9d00` | a JPEG at the 6230 camera's own size, baseline 4:2:0: a fractal with grain |

The real-time suite (`tools/measure/ngfxe-bench/js/rt-rows.mjs`) puts the `rt-` files on the phone over its cable;
its larger media (an MP3, an AAC, two 3GP clips and two large JPEGs) are in the assets' `test-media`, with their own
README.

## `tone660-info.mp3`

Made with ffmpeg 8.1.1 and its libmp3lame, then one byte changed:

```sh
ffmpeg -f lavfi -i "sine=frequency=660:duration=4:sample_rate=22050" -ac 1 -c:a libmp3lame -b:a 24k \
  -fflags +bitexact -flags:a +bitexact -id3v2_version 0 tone660-ff.mp3
```

ffmpeg writes the Info frame's header without the copyright, original and emphasis bits (`FF F3 70 C0`), while
libmp3lame's audio frames have the original bit set (`FF F3 30 C4`). The Info frame's fourth byte is then set to the
audio frames' (`C0` to `C4`), as LAME's own tag writer sets it. That is the only change.

`tiku_card` plays it from a memory card on the 6230: 05.50 checks every frame's channel mode, copyright, original and
emphasis bits against the first frame's, so the file as ffmpeg wrote it fails at its second frame
([the known limitations](../../docs/reference/known-limitations.md)).

## `tone660.aac` and `clip660.3gp`

Made with the same ffmpeg, its own AAC encoder and the OpenCORE AMR-NB encoder it links:

```sh
ffmpeg -f lavfi -i "sine=frequency=660:duration=3:sample_rate=22050" -ac 1 -c:a aac -b:a 24k \
  -fflags +bitexact -flags:a +bitexact -f adts tone660.aac
ffmpeg -f lavfi -i "color=c=0xF800F8:size=128x96:rate=15:duration=3" \
  -f lavfi -i "sine=frequency=660:duration=3:sample_rate=8000" -c:v h263 -qscale:v 10 -g 15 \
  -c:a libopencore_amrnb -ar 8000 -ac 1 -b:a 12.2k -fflags +bitexact -flags +bitexact -map_metadata -1 \
  -f 3gp clip660.3gp
```

`content_plans` plans them for the 6230's Gallery (Music files and Video clips) and has the other phones refuse them;
`tiku_content` puts them on the 6230 over its cable and on its memory card, and plays them.

## `rt-heavy.mid`, `rt-sp.mid`

Written by `node tools/measure/ngfxe-bench/js/tunes.mjs DIR`. `rt-heavy.mid` is byte for byte the tune the heavy load's
Sound scene makes for itself (`tests/midlets/rt-load`: `Music.java`), so the ringing tone and the Java player play the
same notes.

## `rt-tone.amr`, `rt-640x480.jpg`

Made with ffmpeg 8.1.1 (its `-fflags +bitexact -flags +bitexact` output, which the commands make again byte for byte):

```sh
BX="-fflags +bitexact -flags +bitexact"
CH="aevalsrc=exprs='0.25*sin(2*PI*220*t)+0.2*sin(2*PI*277.2*t)+0.2*sin(2*PI*329.6*t)+0.1*sin(2*PI*1760*t)*sin(2*PI*3*t)+0.05*(random(0)*2-1)|0.25*sin(2*PI*246.9*t)+0.2*sin(2*PI*311.1*t)+0.2*sin(2*PI*370*t)+0.1*sin(2*PI*2093*t)*sin(2*PI*2*t)+0.05*(random(1)*2-1)':s=44100:d=8"
ffmpeg -f lavfi -i "$CH" -ac 1 -ar 8000 -c:a libopencore_amrnb -b:a 12.2k $BX rt-tone.amr
ffmpeg -f lavfi -i "mandelbrot=size=640x480:start_scale=2:end_scale=2" -frames:v 1 \
  -vf "noise=alls=12:allf=u,format=yuvj420p" -q:v 8 $BX rt-640x480.jpg
```
