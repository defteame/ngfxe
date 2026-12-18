<!-- SPDX-License-Identifier: MPL-2.0 -->

# Known limitations

What ngfxe does not do yet, or does more simply than the phone. The firmware runs unmodified. The shortfalls are in the
hardware models and the emulated network around it.

The page goes from what a user meets to what a developer needs:

- [the phones](#the-phones) and [their features](#by-feature), the detail behind [the phones' page](phones.md);
- [the web app and the desktop app](#the-web-app-and-the-desktop-app);
- [other limits](#other-limits);
- [each hardware model's simplifications](#the-hardware-models), for developers.

## The phones

Ten phones are offered in both apps and on the command line: the Nokia 6220 (RH-20), 6610i (RM-37), 3220 (RH-37),
5140 (NPL-5), 7250i (NHL-4JX), 3100 (RH-19), 8310 (NHM-7), 6020 (RM-30), 1600 (RH-64) and 2300 (RM-4).

The DSP stand-in (high-level emulation, `--dsp hle`) is offered only for the 6220's and the 6610i's builds. Every
phone's default, and the only mode of the others, runs the DSP's own code (low-level emulation, LLE).

One more, the Nokia 6230, is still being brought up. The README's [In the works](../../README.md#in-the-works) says what
follows.

### The Nokia 6230

The Nokia 6230 (RH-12, on the TIKU chip) is still being brought up.

A developer build of the command line (`--features
tiku`) runs its firmware to the idle screen with its panel, keys and SIM, its DSPs on their own code, its sound (the
start-up tune, key tones, a ringing tone), the FBUS cable, infrared and its radio on the virtual network: it camps,
calls with the far end heard, sends and receives short and multimedia messages, browses over GPRS and installs Java
apps over the air, with no EDGE. Its microphone is heard in calls (the echo test sends it back). Java apps, pictures,
tones and cards are installed, and its content is read, saved, added and deleted as on the other phones with file storage. AMR recordings
install into Gallery › Recordings by cable and infrared, and play. MP3 and AAC music go into Gallery › Music files and
3GP clips into Gallery › Video clips by cable, and play; any file goes into a folder of its Gallery you choose. What
05.50 keeps but does not play (WAV, M4A, MP4) goes into such a folder with a note, and is turned down elsewhere, in
the phone's words. 05.50 checks every frame of an MP3 against its first. A file whose first frame is a tag frame (Info
or Xing) with other header flags than its audio's, as ffmpeg writes it, fails that check: a short one resets the
phone and a longer one stops after a second or so; the install says so. Files without a tag frame, or with LAME's
own, play.
No Java app goes by infrared: the phone takes none that
way. gnokii and Gammu know it over the cable; Nokia PC Suite 5.62's request for a serial port is refused by the phone,
as a real one's would be: its firmware has no serial port to turn the cable into, whatever the cable. The charger, a
headset with its button and the SIM card's holder can be plugged in and out while it runs; it takes no car kit,
loopset or battery setting. Its FM radio plays with a headset in, and its camera takes photos and video clips,
which play back with their sound. A memory card goes in its slot while it is off, as the real one's lies under its
battery: the phone formats it, reads and writes it at the card's pace, and a card can be made here with your files
on it. Files go onto the card and come off it as with a card reader while the phone is off (a running phone is
switched off and on again for them), and a running phone's are deleted over its cable. Its Bluetooth
chip starts with the phone and sleeps as on a real one, so the phone sleeps deeply too. Bluetooth switches on and off,
but no other device is around: a search finds none. Its factory image comes from the package's first boot without the
variant's own settings (wallpaper, bookmarks, download links, menu shortcuts, certificates): the phone keeps its
firmware's. The apps offer it marked *Early* only where set for it: the web app with the flag `models.early` (on in
dev and in a local build), the desktop app built with `--features tiku`. Both make its image from a person's own
installer by the same first boot, which takes a few minutes (about four and a half in Chrome on a busy computer), or
download it from a registry that has one. The 6230's ready-made image is listed on dev alone. Its two flash memories
travel together through the [staged publishing process](../formats/images-manifest.md#presigned-links).
Each phone keeps both the NOR and the NAND (the gallery's storage). Some tasks still run below real time,
including start-up and video playback. The status bar shows power, battery, lights and vibra. The screen dims
with its light.

### The Nokia 8310

- Its ringing tones, message tones and game sounds play as a small buzzer sounds. How it sounds is an estimate from the
  data sheets of similar buzzers, not measured on a real 8310.
- Its screen changes at once. On the phone the old picture takes a moment to fade.
- Its screen's colours are read by eye off photos of real phones, not measured. They do not change with the angle you
  look from, as the real ones do.
- A call takes more of your computer than on the other phones: in a browser its first seconds may run slower than real
  time.
- Its older firmware 04.04 does not start in ngfxe yet. Use 06.20 or 06.04.
- Its radio chip's receive delay is fitted to its cell search, not measured ([the table](#the-table)). Samples still in
  that delay when a receive window closes are dropped. Whether the phone itself passes them on is not known.

### The Nokia 3100

Its radio chip's receive delay is fitted to its cell search, not measured ([the table](#the-table)). Samples still in
that delay when a receive window closes are dropped. Whether the phone itself passes them on is not known.

### The Nokia 1600

- No flash memory read from a 1600, nor a product or permanent-memory file of one, is known. So the values a factory
  tunes on each phone (its radio's levels, its battery's readings) are made from Nokia's nominal ones in the package,
  each marked as made. If they hold, nothing shows.
- Its radio chip's receive delay and transmit lead are fitted to its cell search and to the network's timing, not
  measured ([the table](#the-table)).

### The Nokia 2300

- No flash memory read from a 2300 is known. Its image is laid without the values a factory tunes on each phone (its
  radio's levels, its battery's readings), and it registers and takes calls without them.
- Its radio chip's receive delay is fitted to its cell search, not measured ([the table](#the-table)).
- Its screen's colours are taken from photos and videos of real phones, not measured on one. Its screen changes at
  once, where the phone's old picture takes a moment to fade.
- gnokii asks for the phone's IMEI and its version together, and the 2300's link then stalls: the version's answer
  never leaves. Asked one at a time, both are answered. Gammu's identify now and then restarts it
  ([Gammu's identify on the 2300](#by-feature)).

## By feature

| Feature | What is missing or simplified | Phones |
|---|---|---|
| Calls | Speech calls only, one at a time: no data calls (CSD, HSCSD), no call waiting, hold or conference. The far end is ngfxe's: by the number dialled, an echo test, music on hold or a tune. | all |
| Speech in a call | With the DSP's own code, both ways through the phone's codec (full rate; EFR and AMR as options; the 6610i, the 3100 and the 8310 have no AMR); the far end sends frames for full rate, EFR and AMR 12.2 only, so AMR's other modes are silent. The streams' additional AMR modes (10.2, 7.95 and 4.75) are available only for the test patterns. With the stand-in there is no speech codec: ngfxe plays the far end's sound to the earpiece itself, and the microphone is heard only as the echo test's echo. | all; the stand-in on the 6220 and 6610i |
| Volume | Each sound plays at the level the phone sets for it: the ringing volume, the keypad tones' level, the call's volume. How loud the loudspeaker is against the earpiece is not modelled: each sound at its default plays as the phone's DSP makes it. Through a headset, a car kit or a loopset a sound plays by its code against the phone's own references. With the stand-in, a change of volume is heard from the mixer's next 10 ms, not from the phone's write. | all |
| Text messages | The network sends a phone plain text of up to 6 messages (918 characters, 402 where a character is outside the GSM alphabet). The 3100, 3220, 5140 and 6020 show it as one message (the 6020 joins all 6, the most ngfxe's network sends), the 6220 joins 4 messages, the 6610i and 7250i 3, and the 8310, 2300 and 1600 show each message on its own. There are no ringing tones, operator logos or picture messages. | all |
| Voice recorder | Records silence with the stand-in. | 6220 (the stand-in's one phone with a recorder) |
| Data | GPRS with coding schemes CS-1 to CS-4 (`--net cs=`). With the stand-in, one packet-data timeslot. No EDGE (EGPRS). | 6220, 3220, 5140, 6230, 6020 have EDGE on the hardware |
| Calls and texts during data | While receiving data and for about 4 s afterwards, the phone is on the packet channel and misses pages on the common channel. A call to it fails. A text arrives within half a minute or when the phone next uses the network. | Phones using packet data |
| Data connections | With the DSP's own code, a new data connection opened just after a download can fail ("Connection not available") until the phone finds the cell again, about 20 s later. It happens when the key's tone starts at one moment of a radio frame: at 1 of 24 moments tried on the 5140, at none of 64 on the 6220, 6610i, 3220 and 7250i. The Silent profile, which turns keypad tones off, avoids it. | 5140 |
| Multimedia messages | With the stand-in the 6220 06.34 receives the notification of an echoed message but refuses the message about five minutes later. The 6610i 04.40 can leave an incoming message unfetched. Use the DSP's own code to fetch these messages. | 6220 06.34, 6610i 04.40 |
| Date and time | The network sends its time once a start, as the phone registers: a change of the computer's time zone while the phone runs reaches it at its next start. A new 8310, 2300, 1600 or 6230 starts with Auto-update of date and time Off, as Nokia's phones did: on these phones, switch Auto-update on in the phone's own menu. | all |
| Network | One emulated cell and operator: no handover, frequency hopping or ciphering, no neighbour cells. The stand-in reaches the network message by message, not in radio bursts, with no measurement reports. With the internet on, the operator sends its settings 15 seconds after first registration. | all |
| Java apps on the web | A Java app that asks only for pictures over HTTP gets them as the browser would, fitted to the screen, when page conversion is on. | 6220, 3220, 5140 |
| Java's `https://` | Does not connect. The 5140 asks the operator's proxy for a tunnel, which ngfxe's proxy does not offer; the 3220 and the 6020 make their own secure connection, older than today's servers accept. The 6220, 6610i, 7250i and 3100 offer Java no `https://`. | 5140, 3220, 6020 |
| SIM | A built-in test SIM only: fixed authentication, no SIM Toolkit; a PIN or none. Some of its control bits are stored, not acted on. | all |
| IMEI | Not emulated: `*#06#` shows question marks. | all |
| Warranty screen | Not emulated: its fields are empty. `*#92702689#` shows zeros and no purchase date; `*#7760#` shows no production serial number, or 0. | all; `*#7760#` all but the 8310 |
| Camera | Stills come from ngfxe's own JPEG encoder; the camera accelerator is emulated at its interface. | 6220, 6610i, 3220, 5140, 7250i, 6020 |
| Camera on the 6230 | The phone encodes JPEGs and video clips itself. Its pictures can differ slightly from real ones because the precise arithmetic of TI's image and video extensions is unknown. | 6230 |
| FM radio | Five emulated stations playing built-in sounds, heard in mono; a headset must be plugged in, as on the phone. The volume keys change how loud they play on the 8310 alone. | 6220, 6610i, 5140, 7250i, 8310, 6230, 2300 |
| Pop-Port camera and radio | The Nokia Fun Camera and the FM radio headset, the 3100's camera and radio, plug into its Pop-Port and are not emulated. | 3100 |
| Transmit windows | Each window's last 45 samples (60 for an access burst) are the empty FIFO's: the model sends 0 there. What a real MFI sends there, and how the radio chip's lead splits between transmit and receive latency, is not known. | 3100 |
| Infrared | Slow infrared (SIR) only. PC tools reach it through `ngfxe irda gateway` ([how](../guide/running-ngfxe.md#infrared)). | 6220, 6610i, 5140, 7250i, 8310, 6230, 6020 |
| FBUS cable | The UART sets no error bits and does not detect a PC's rate: both ends always run at the phone's. | all |
| A request the firmware cannot take | Some requests of old PC tools make the firmware reset the phone, gnokii's `--getprofile` among them. The apps start the phone again from its memory and say so; `ngfxe run` ends. | 6220, 6610i, 3220, 5140, 7250i, 3100, 6020 |
| Codes that restart the phone | `*#7220#` and `*#7230#`, and on the 3100's 03.10 OK to a speech codec code, make the firmware reset the phone. The apps start it again from its memory and say so; `ngfxe run` ends. | 6610i, 7250i, 3100 |
| Gammu's identify on the 2300 | Now and then it restarts the phone. Its SIM-lock request makes the firmware read the lock data, which ngfxe does not hold, and on that empty read the firmware frees a pointer it never set. The 3100, 3220 and 6610i take the same path, harmlessly in every run so far. | 2300 |
| Asserts and resets | On the 3220's 06.22 and the 6020's 05.22 ngfxe finds the assert handler by its shape and its own message alone: no run there has hit an assert yet, so that one stops a run and is rewound to is inferred, not seen. An unplanned reset is caught. | 3220, 6020 |
| Accessories | The stereo headset and the TTY adapter (HDA-10) are not offered: no identity is known for either. | all but the 8310 |
| Functional covers | The 3220's Fun Shell: its presence, its link and the Java suite it installs; not its own software, its LEDs (the app draws them) or its motion sensor. The 5140's GPS shell: its link only, no GPS answers. | 3220, 5140 |
| Push-to-talk | The operator's service inside the emulated network, with its test peers; two emulated phones in one group only from the command line (`--poc-link`). | 5140, 6020 |
| Streaming | The operator's own server and its one clip, the project's test patterns (`--net stream=on`, from the command line; [streaming](../../src/emulator/libs/network/ngfxe-ipnet/README.md#streaming)). Audio alone: the 6230 refuses a stream that has video beside its audio, and no video is offered. The clip's AMR mode is the one the cell's packet channel carries in real time, 4.75 kbit/s at the default CS-1 up to 12.2 at CS-4. | 6230 |
| Battery | The ADC converts at once. With the stand-in, the burst-timed battery sample and its interrupt never come. The 6230's battery stays full. | all; the sample: 6220, 6610i |
| Bluetooth, memory card | The 6230 changes cards only while off. Inserting, removing or adding files to the card restarts a running phone. Bluetooth discovery finds no other devices. | 6230 |
| Java apps on a memory card | The 6230 does not install one: its Gallery says "File format not supported". | 6230 |
| A memory card's size on disk | Each of the three sessions a phone keeps for its replays, and an older one a snapshot needs, keeps the card as it started, compressed: a card full of photos and music compresses little, so it makes the phone's folder larger by up to three times its size, and once more for each such snapshot. | 6230 |
| Replay logs from 0.4.3 and earlier | A log those versions recorded from power-on plays back with the chip id ngfxe now gives these phones (it was the pair's other), so after the firmware reads the id it may end elsewhere than its session did: a log names no version or chip id to tell it by. A log that starts from a snapshot plays back as recorded. | 6220, 3220, 5140 |
| Snapshots, rewind, replays | A snapshot restores only in the DSP mode it was taken in. The apps keep a rewind ring (`--rewind 100M:4`) whose capture is offered only after a failure: there is no stepping back on demand. The apps record each session's replay log, and only `ngfxe run --replay` plays one back. A phone keeps the last three replays and the compressed starting image of each. It retains an older replay while a snapshot depends on it. After deletion of the snapshot the next start can discard that replay. | all |

## The web app and the desktop app

Both run the same core, so a phone behaves the same in each. What differs is what each can reach on your computer.

| Feature | Web app | Desktop app |
|---|---|---|
| Platform | a browser | Windows only |
| Real web pages in the phone's browser | through the site's gateway (`ngfxe-gateway`), where the site has one: on the hosted site, to public addresses on ports 80, 443 and 8080; off without one | your computer's own connection |
| Java's own connections (`socket://`, `datagram://`) | the gateway's relay, where the site switches it on: on ngfxe.com, TCP to ports 80, 110, 143, 443, 993, 995 and 8080 and no UDP; a gateway you run yourself can also allow chosen UDP ports ([the relay](../../src/hosting/apps/ngfxe-gateway/README.md#the-relay)) | TCP and UDP to the public internet, any port but TCP's 25 |
| PC tools over the FBUS cable or infrared | through `ngfxe bridge` on your computer, once the browser has asked you ([how](../guide/running-ngfxe.md#bridge)); not in Safari on an `https` site | the app listens on TCP itself |
| Camera and microphone | the browser's, as it allows | the computer's, which the app asks once per phone |
| The DSP stand-in | a second module: switching restarts the core, the phone stopped | one core runs both |
| The DSP's own code | translated to WebAssembly; a call's first seconds are slower on a page that is not cross-origin isolated | translated to native code |
| Snapshots | kept in the browser's storage, each also downloaded | files |
| The 6230 (*Early*) | its own module, downloaded on a page that holds or makes one, where the page offers it | in a build with `--features tiku` |

The command line (`ngfxe run`) differs from both:

- It has more DSP choices: `null`, `shadow` and `replay:FILE`.
- It plays replay logs back, and links two push-to-talk phones.
- It plays no sound. `--audio-out` writes a WAV file.
- Its camera and microphone are a file, a test pattern, the built-in phrase or none.

## Other limits

- The network is emulated: one virtual cell with just enough of an operator to register, page, call, text, carry
  multimedia messages and GPRS. Real sites are reached only when asked (`--net internet=host`, or the apps' internet
  setting).
- No firmware is included in the repository. You provide your own
  ([the firmware you bring](../guide/running-ngfxe.md#the-firmware-you-bring)).
- No reference phone is measured. Timings come from data sheets and the firmware's own behaviour. A value chosen
  without them is tagged `[S]` in the code, and one not known `[U]`
  ([evidence tags](../../CONTRIBUTING.md#evidence-tags)).

## The hardware models

For developers. Each device model sits on one rung, and moves up only when something measurable breaks without the
next:

| Rung | Name | What the model does |
|---|---|---|
| L0 | inert | decodes an access, answers a constant or stores what was written, logs each access |
| L1 | functional | the right answer in the right order, with no claim about when |
| L2 | timed | L1 plus plausible timing: a delay the firmware's polling loop can observe |
| L3 | cycle | cycle-accurate |

At any rung a register may carry an L1c contract: a write outside its legal mask is announced (`Contract::Warn`)
or stops the model (`Contract::Abort`).

### How a model declares its rung

Every device model declares a literal (`Fidelity` and `Rung`, in
`src/emulator/libs/core/ngfxe-emu-core/src/fidelity.rs`):

```rust
const FIDELITY: Fidelity = Fidelity { device: "cbus", rung: Rung::L1, target: Rung::L2 };
```

A shortcut that is no model's own (a node's seam, a stand-in) is an entry of its module's one list, beside the code it
describes:

```rust
#[expect(dead_code, reason = "cargo xtask check-debt reads the rows from the source")]
const DEBT: &[Fidelity] = &[
    // the mail interrupts raised from the rings' cursors by the UPP's rule
    Fidelity { device: "mail", rung: Rung::L1, target: Rung::L2 },
];
```

A model below its `target` has a row in the table below, keyed `<crate>::<device>`. `cargo xtask check-debt` holds
the declarations to the table. Each of these fails:

- a model below its target without its row;
- a row whose rung or target differs from the code;
- a row not so keyed;
- a `ported` row that no declaration backs;
- a DSP slot a registered build declares `Null` that the `dsp-null` row does not name (`<build id> <slot path>`).

The check cannot see a model that declares no `Fidelity`.

### The table

How to read it:

- Rows keyed by a TIKU crate (`ngfxe-node-tiku`, `ngfxe-ip-tiku`) are about the 6230's chip.
- The six rows at their target describe a shortcut that target allows. `check-debt` reports them as rows that can
  close.
- "Own code" means the DSP runs its firmware's program (LLE, every phone's default). "The stand-in" is high-level
  emulation (`--dsp hle`).

<!-- DEBT-TABLE-BEGIN -->

| device | rung | target | what is simplified | what would show it | ported |
|---|---|---|---|---|---|
| `ngfxe-ip-upp::cbus` | L1 | L2 | A transfer to the power chip takes only its data bits' time; writes to bus device 5 are dropped. | A driver that times a transfer; a chip at device 5. | yes |
| `ngfxe-pmic-uem::uem` | L1 | L2 | The ADC converts at once; the over-voltage and SIM-error interrupts never fire, nor, with the stand-in (which reports no transmit burst), the burst-timed battery sample. | A scenario needing those; a measured battery curve. | yes |
| `ngfxe-ip-upp::brain` | L1 | L2 | DMA adds no time; only the request lines of the LCD, the camera, IrDA and, on the UPP2M, the main processor's sound exist. | A DMA from another peripheral stalls; a refresh near its timeout. | yes |
| `ngfxe-part-mem::nor` | L1 | L2 | Program and erase take a fixed typical time; one cut short by a reset still completes. | A reset mid-erase. | yes |
| `ngfxe-ip-upp::ctsi` | L2 | L3 | Timers are not cycle-accurate; a deep sleep stops only the main processor. | Anything that times a sleep. | yes |
| `ngfxe-ip-upp::ACCIF` | L1 | L2 | The FBUS UART sets no error bits and has no rate detection; IrDA is SIR only. | A driver polling a bit that never moves. | yes |
| `ngfxe-ip-upp::EBUSC` | L1 | L2 | Wait states, the flash write-enable and bus errors have no effect. | A flash write outside the driver's enable bracket. | yes |
| `ngfxe-ip-upp::LEAD3MMI` | L1 | L1 | The DSP memory interface's settings are latched, not applied. | Nothing the firmware reads. | yes |
| `ngfxe-ip-upp::DSPMIF` | L1 | L1 | DSP start and bank hand-overs are latched; bank ownership is not enforced. | Firmware that stops the DSP. | yes |
| `ngfxe-node-upp::scratch (8 blocks)` | L0 | L1 | A block with no model stores what is written and announces its first access. | A `SCRATCH` line on stderr; golden runs have none. | yes |
| `ngfxe-node-upp::rhea latch` | L0 | L1 | Own code: an undeclared DSP I/O port stores what is written. | A DSP waiting for a hardware-set bit. | yes |
| `ngfxe-ip-upp::uif` | L1 | L2 | The LCD link has no timing: its status always reads ready. | LCD words written faster than the link. | yes |
| `ngfxe-ip-upp::TESTIF` | L1 | L1 | Some pairings of the power-up self-test wiring are guessed. | A self-test that depends on one. | yes |
| `ngfxe-ip-upp::mbus-usart` | L1 | L2 | The 8310's MBUS: a byte goes out and comes back at once; nothing else talks on the bus, so nothing arrives but the phone's own bytes and no receive error is raised; the bus counts as idle whenever the USART is on (inferred: the idle interrupt as a level), its idle time not counted. | A service tool or accessory on the MBUS; a driver that times a byte. | yes |
| `ngfxe-ip-upp::SIMIF` | L2 | L2 | Some SIM control bits are stored, not acted on. | A mute or removed card. | yes |
| `ngfxe-part-camera::camhwa` | L1 | L2 | The camera accelerator is emulated at its interface; stills use ngfxe's own JPEG encoder. | A camera register read back. | yes |
| `ngfxe-part-camera::tcm8100` | L1 | L2 | The 6230's camera sensor: its sizes and formats, its test picture and its picture rate. Exposure, white balance and the colour effects are stored, with no effect on the picture. In the raw format (high image quality) a cell's light is the square of the pixel, and the exposure and gain told after the picture are fixed. | A picture whose brightness or tint the phone sets; a raw picture's shadows. | yes |
| `ngfxe-part-wireless::bc213143a` | L1 | L2 | The 6230's Bluetooth chip at its UART and five lines: the link's two packets, its start (its version, its persistent keys, a warm reset), the first four transport commands, and sleep and wake on the lines; and, as a controller with nobody around, what the Bluetooth menus send: its address, the phone's name and visibility, and a search that ends after its length with no device. Its version code is one the firmware does not list, which takes the default table of keys (the address alone); its boot, wake, answer and busy times are chosen. Any other command is answered as unknown: no link and no other device. | A device to pair with, send to or find. | yes |
| `ngfxe-part-sim::minisim` | L1 | L1 | A built-in test SIM: fixed authentication, no SIM Toolkit. | A real network; SIM Toolkit menus. | yes |
| `ngfxe-dsp-hle-mdi::dsp_l1` | L1 | L2 | The stand-in has no neighbour cells, ciphering, measurement reports or call speech, and reports no transmit burst to the power chip. | Firmware waiting on a message it never sends; the power chip's burst-timed battery sample and its interrupt, which never come. | yes |
| `ngfxe-dsp-hle-mdi::dsp_l1.api-ram` | L1 | L2 | The stand-in reaches the mailbox RAM directly, not by bus accesses. | Nothing the firmware sees; bus accesses would move saved counters. | yes |
| `ngfxe-dsp-hle-mdi::dsp_l1.bank-peek` | L1 | L2 | The stand-in reads songs from the shared bank and the audio tables from the DSP image in flash through a peek of the MCU's view, ignoring ownership. | Enforcing ownership would refuse some of its reads. | yes |
| `ngfxe-dsp-hle-mdi::dsp_l1.sssr-latch` | L1 | L2 | The stand-in samples a timer-block bit directly. | A register read would move saved timer state. | yes |
| `ngfxe-dsp-hle-mdi::dsp_l1.sleep-port` | L1 | L2 | The stand-in calls the sleep controller directly. | Register accesses would move its sync points. | yes |
| `ngfxe-ip-upp::CODER` | L1 | L2 | Own code: no A5 ciphering keystream. | A network that ciphers. | yes |
| `ngfxe-ip-upp::SCU` | L1 | L2 | Own code: RF chip transfers complete at once. | A DSP that times a transfer. | yes |
| `ngfxe-ip-upp::RxM` | L0 | L2 | Own code: latches only. | The first DSP access to it. | yes |
| `ngfxe-ip-upp::MFI` | L1 | L2 | Own code: link transfers are instant; the transmit ramp is not applied. Two facts of the FSMs are the node's: the TIKU node (the 6230) takes `MFIRXFSMPCR` as the RX program counter and ends a run at its program's control entry; the UPP node keeps the register a latch and goes on past the entry. On both an RX run waits at `0x0180001F` for its open window's close (inferred from the 8310's sensitivity). The other control entries are not executed on either. | A measured transmit level; a program that waits at a control entry. | yes |
| `ngfxe-subsys-lead3::mfi.air` | L1 | L2 | Own code, network off: the receiver hears fixed-level noise. | Any signal. | yes |
| `ngfxe-ip-upp::uif.codec` | L1 | L2 | Own code: the audio link's enable conditions are assumed. | A sound started in a way they miss stays silent. | yes |
| `ngfxe-node-upp::speaker-amp` | L1 | L2 | A phone with a loudspeaker amplifier plays its loudspeaker path at the amplifier's level in the mix while the amplifier is on: a level matched to a measured loudness, not its own gain with the other phones' output stages. The 2300's plays 6.6 dB up and the 1600's 12 dB, each as loud as the 6610i's ringing tone, measured on both. | A ringing tone louder or quieter than the other phones'. | yes |
| `ngfxe-ip-upp::uif.wave` | L1 | L2 | The UPP2M's main processor sends its sounds five words at a time; how many the chip asks for at once is not known. The DSP's words are not heard meanwhile. | Firmware that counts on finer steps of the DMA's position; two sounds at once, one from each processor. | yes |
| `ngfxe-part-rf::helgo` | L1 | L2 | Own code: the RF chip's registers only store. | A register read expecting the chip's value. | yes |
| `ngfxe-part-rf::hagar` | L1 | L2 | Own code: the RF chip's registers only store, and a read goes unanswered; the receiver's absolute gain is not measured, and how its steps split across the control words is provisional; the start of a tracking window is fitted. | A register read; a receive level the phone's own tuning reads otherwise; a build whose tracking the fitted start does not serve. | yes |
| `ngfxe-part-rf::mjoelner` | L1 | L2 | Own code: the RF chip's registers only store; the receiver's gain steps on a chosen reference, its level in each band fitted to one unit's calibration, and a measurement read answers a fixed value. | A register read expecting the chip's value; a receive level another unit's tuning reads otherwise. | yes |
| `ngfxe-part-rf::hugin` | L1 | L2 | Own code: the RF chip's registers only store, and nothing is read back; the receiver's gain follows the firmware's own level tables, not a phone's tuning. | A receive level a phone's own tuning reads otherwise. | yes |
| `ngfxe-node-upp::helgo-scheduled` | L1 | L2 | Own code: the Helgo's tuning comes from rules standing in for the SCU's scheduled frames, which go only to a die whose model takes them (the Mjoelner's). | A Helgo build that tunes a window only by a scheduled frame: a neighbour cell on another carrier. | yes |
| `ngfxe-node-upp::rx-delay` | L1 | L2 | Own code: the Mjoelner's, the HAGAR 5's and the Hugin+'s receive delays (from a sample's instant on the air to its word in the DSP's FIFO) are fitted to centre their builds' cell searches, not measured; the service manuals' RF chapters give the chains but no latency. | A measurement of a chain's latency; a build whose cell search the fitted delay does not centre. | yes |
| `ngfxe-pmic-uem::uem.dbus` | L1 | L2 | Own code: the power chip's DSP-side registers drive nothing. | A status the chip sets itself. | yes |
| `ngfxe-ip-upp::CDMA` | L0 | L2 | Own code: the channel decoder does not decode. | A DSP using its result. | yes |
| `ngfxe-ip-upp::sti.dsp` | L0 | L1 | Own code: DSP trace messages are framed by an assumed rule. | A misframed message. | yes |
| `ngfxe-ip-lead3::RHEA` | L0 | L1 | Own code: only the CPU domain stops at `IDLE`. | A DSP timer that should stop. | yes |
| `ngfxe-ip-lead3::lead3.page` | L0 | L1 | Own code: the DSP's private I/O pages are latches. | A DSP timer the firmware awaits. | yes |
| `ngfxe-ip-lead3::lead3.dma` | L1 | L2 | Own code: DSP DMA takes one tick a word. | A transfer the firmware times. | yes |
| `ngfxe-ip-upp::mdi.irq` | L1 | L1 | Own code: mailbox interrupts follow an assumed rule. | Mail taken a run late. | yes |
| `ngfxe-ip-wd2::pda.dif` | L1 | L2 | The 6230's display port hands each FIFO word to the panel at once; its drained bit always reads set. | A driver that times a transfer; a slow panel. | yes |
| `ngfxe-ip-wd2::pda.ccp` | L1 | L2 | The 6230's camera port tells a picture's start and end by its status and interrupt; the picture's words pass to the copy engine together at its end, and its FIFO read by the MCU gives 0. | A driver that reads the FIFO itself or times a transfer. | yes |
| `ngfxe-ip-wd2::pda.mmc` | L0 | L1 | With no card in, the 6230's card port ends a command at once with no response and an error bit, raising its two interrupts. With one in, commands and blocks take the bus's clock and chosen times for a block's access and store; one error bit and the slow clocks are chosen. | A driver that tells the error bits apart; a card's timing measured. | yes |
| `ngfxe-part-display::lcd.te` | L0 | L2 | The 6230's panel holds its tearing line high while TEON is on; no pulse per frame at the pin (its interrupt is the `ngfxe-node-tiku::tearing` row's). | Firmware that reads the line's level for an edge. | yes |
| `ngfxe-ip-lead3::lead3.api` | L0 | L1 | TIKU's die: the API control words are latches; a write to `API_IR` raises the net its node wires; no status bit is set. | Software waiting on a status bit. | yes |
| `ngfxe-ip-lead3::lead3.dsptimer` | L0 | L2 | Own code (TIKU's die): the DSP timer's registers are latches; it neither counts nor interrupts. | A DSP waiting on its timer. | yes |
| `ngfxe-ip-lead3::lead3.dspsio` | L0 | L1 | Own code (TIKU's die): the DSP serial port's registers are latches; nothing is sent or received. | A DSP waiting on a ready bit. | yes |
| `ngfxe-ip-tiku::gprscip` | L0 | L1 | The GPRS cipher block stores its key and control words and makes no keystream; data passes unchanged. | A network that ciphers GPRS. | yes |
| `ngfxe-ip-tiku::c349` | L0 | L1 | The unnamed block beside the 2G body stores what is written. | A DSP reading a value the block sets. | yes |
| `ngfxe-ip-tiku::xfer` | L1 | L2 | The A-DSP's transfer block moves a channel's words the moment it starts, through the A-DSP's own view of memory, and its end comes at once: a transfer takes no time. No status or error is ever raised. | A recording's timing; firmware that times a transfer or handles its errors. | yes |
| `ngfxe-ip-tiku::hwe` | L1 | L2 | The A-DSP's extensions for image and video (the DCT/IDCT, the motion estimation, the pixel interpolation) give H.263's transforms and sums, but TI never published their exact arithmetic: the transforms' rounding and the registers' timing are ngfxe's, so a recorded clip's pixels may differ slightly from a real 6230's. | A clip recorded on a real 6230 compared pixel by pixel. | yes |
| `dsp-null` | L0 | L3 | A slot declared `Null` holds its DSP in reset; no build declares one. | Missing DSP services. | n/a (a declaration, no model) |
| `ngfxe-part-mem::nand-adapter` | L1 | L2 | The TIKU EDGE boards' NAND adapter completes a command at once over the node's medium `nand` (saved whole in `medium.nand`); bit 8 of a command is ignored, the only error is an address past the array, and the identity word and NAND id are chosen values. | A driver that times a command or reads the identity. | yes |
| `ngfxe-emu-bus::medium` | L1 | L2 | A medium no view maps (the 6230's NAND) is saved whole: 8.25 MiB in every snapshot and rewind capture, 66 MiB in the default rewind ring of 8 (`REWIND_SLOTS_DEFAULT`). The NOR is saved as the chunks that differ from the die as laid. | A snapshot's or the rewind ring's size with a NAND; the time a save takes. | n/a (a section's layout, no model) |
| `ngfxe-node-tiku::latches` | L0 | L1 | A block on the boot's path with no model stores what is written and announces its first access. | A latch block's line on stderr; a driver waiting on a bit it sets. | yes |
| `ngfxe-node-tiku::rom.decrypt` | L0 | L1 | The boot ROM: the block cipher entry returns at once, the buffer unchanged. It holds only because the block at image `+0x13A` is blank on every die laid here. | A die dumped from a real phone, whose block at `+0x13A` is filled. | yes |
| `ngfxe-node-tiku::rom.cipher-init` | L0 | L1 | The boot ROM: the cipher's set-up entry returns at once, with no context made. | As `rom.decrypt`: a filled block at image `+0x13A`. | yes |
| `ngfxe-node-tiku::rom.status` | L0 | L1 | The boot ROM: the status entry returns `0x90` (the constant Nokia's x86 build of the 6230i uses); the part's value is unread. Bit 8 clear makes the security data read `0xFF`. | A die or feature needing the security data; the entry's other callers, which no boot reaches. | yes |
| `ngfxe-node-tiku::rom.number` | L0 | L1 | The boot ROM: the entry whose number the phone puts into its answer about the SIM lock returns 0, for which the phone says it has none; the part's number is unread. | A PC tool that reads the 6230's SIM lock. | yes |
| `ngfxe-node-tiku::boot-stage` | L0 | L1 | The on-chip boot stage leaves one bit, `SCR` bit 2 set at reset; its other effects are unread, and a ROM address other than the three declared stops the run. | A block the stage leaves otherwise; firmware reaching another ROM entry. | yes |
| `ngfxe-node-tiku::mcu-clock` | L1 | L2 | The MCU runs on a 26 MHz reset clock until the firmware sets BRAIN's `SCR` bit 0, and on its PLL's fixed 123.5 MHz while the bit is set; writes to the PLL change nothing. Each instruction takes the ARM9TDMI's cycles: ARM's table, the load interlocks with the next instructions, a multiply's operand. | Software that programs the MCU's PLL; the reset clock's rate, which no TIKU document gives (13 MHz is the other reading). | yes |
| `ngfxe-node-tiku::mcu-memory` | L1 | L2 | The TI925T's caches are not modelled: every instruction fetched from the NOR or the SDRAM costs three quarters of a cycle more, the caches' misses averaged over them and set by JBenchmark 1.0's 2D and 3D shapes against a real 6230's, and code in the on-chip RAM nothing more; device and uncached accesses, the write buffer and the TLB's walks cost nothing beyond ARM's table. | A loop that stays in the caches (slower than on a phone) or code that misses more than the average (faster); anything timed by uncached memory. | yes |
| `ngfxe-node-tiku::idle-gate` | L1 | L2 | The MCU's clock stops at the idle routine's store to BRAIN's `CCR.CLEAR` naming bit 23, derived from the 6220's idle routine, not measured on a 6230; an interrupt either controller would deliver restarts it at once, with no restart time, and the stop is not counted. | A wake the phone takes time over; power accounting; firmware that stops at another store. | yes |
| `ngfxe-node-tiku::mcu-cp15` | L1 | L2 | The TI925T's CP15 waits for an interrupt on a write to `c15, c8, 0`, as QEMU's model does; TI's table (SPRU671) waits on `c7, c0, 4` and keeps `c15, c8, 2` for compatibility, which are here a cache operation that does nothing and an undefined instruction, and makes `c15, c8, 0` a read-only status, read here as 0 (its dirty-cache bit has no cache to report). 05.50 runs none of the three waits and reads the status once, in the routine at `0xA2E0` that stores the CP15 registers in a record (the read at `0xA314`). The model takes TI's table with the next TIKU behaviour change, or before another TIKU firmware or the 7710 needs it. | Firmware that waits with `c7, c0, 4` or `c15, c8, 2`, or reads the status's bits. | yes |
| `ngfxe-node-tiku::dsps-held` | L0 | L2 | Without LLE mode (the feature `dsp-lle`) both DSP cores are held in reset with their interfaces and shared RAM live; the power-state task never hears from them and resets the phone at 5.7 s of machine time (step 148.8 M). With LLE mode both run their own code, timed as the `dsp-timing` row says. | A run past that point without LLE mode; with it, anything timed by the DSPs' speed. | yes |
| `ngfxe-ip-wd2::brain.pda` | L1 | L2 | Own code (TIKU's die): the system controller keeps its rows; three status bits follow the clock switch's control bits, the rest read 0; nothing it gates is modelled but the MCU's stop (`CCR.CLEAR` bit 23) and its clock's source (`SCR` bit 0). | A wait on another status bit; a clock or reset the software relies on. | yes |
| `ngfxe-ip-wd2::icv` | L1 | L2 | Own code (TIKU's die): each interrupt line's sense (edge or level) is chosen where the software does not show it. | A source needing the other sense: lost or repeated interrupts. | yes |
| `ngfxe-ip-wd2::sdma` | L0 | L2 | Own code (TIKU's die): the system DMA is a store (each channel's `ID` reads what the boot checks); a channel routed to the display port moves its data at once, one on the camera port at a picture's end, and those of the accessory block's rings (infrared) as the rings ask; the rest move nothing. | Another DMA's client: the card, USB; a display driver timing its frame. | yes |
| `ngfxe-ip-tiku::tc` | L0 | L1 | Own code: the memory controller is a store (the LCD controller's words kept, their effect unknown); its copy engine is refused. | Software starting the copy engine or needing the LCD controller to act. | yes |
| `ngfxe-part-power::zocus` | L1 | L2 | The TIKU EDGE boards' current gauge reads the battery's current as it stands, not its mean over the period; both divisors read 1638 and the sleep clock's ticks a 50 ms unit inside the driver's window (`0x449`–`0xA6F`). The phone's own draw is taken as none. | A current that changes inside a period; a battery that runs down. | yes |
| `ngfxe-node-tiku::tearing` | L1 | L2 | The panel's tearing interrupt comes 60 times a second (a chosen rate), and only while the firmware waits for it. | A refresh timed by the panel's own rate. | yes |
| `ngfxe-node-tiku::lport` | L1 | L2 | The accessory block's third port, the Bluetooth chip's: a word leaves two byte-times after the one before it, its transmit interrupt comes as the ring runs empty, and the copy engine's request is up while two words wait. | A driver that times the port, counts its interrupts or sets the request's level. | yes |
| `ngfxe-node-tiku::rhea-latch` | L0 | L1 | A DSP's I/O port no block declares is a 16-bit cell that stores what is written; its first access prints a line. | A `RHEA` line on stderr; a DSP waiting on a bit it sets. | yes |
| `ngfxe-node-tiku::dsp-shared-ram` | L0 | L1 | The RAM the two DSPs share at data word `0x200000` is 64 KiB, the smallest bank holding what the image reaches (up to `0x2041CC`); its true size is unread; an access past that reach prints a line. | A `SHARED` line on stderr. | yes |
| `ngfxe-node-tiku::ctsi-dsp-half` | L0 | L1 | In LLE mode: the CTSI's timing engine is the UPP's, driven by the UPP block's DSP half (the C-DSP its master); that half's interrupt masks stay at reset and its DSP requests read zero; the quarter bit is 12 system clocks; `CTSIPSFTCCWVR` is a store. | Reading the half's masks or requests as a TIKU DSP's; code writing `CTSIPSFTCCWVR` (a `[ctsi]` line on stderr). | yes |
| `ngfxe-node-tiku::dsp-routes` | L0 | L1 | In LLE mode: a CTSI request reaches a Lead3 vector only where the DSPs' handlers are read (bank 9 at vector 14 on both; on the C-DSP banks 5 to 7 at the UPP's vectors 7, 9, 10, 13 and 15 and MFI's requests at 2 and 3; on the A-DSP bank 2 at 12, bank 5 bit 5 at 4, bank 5 bit 15 at 6, bank 6 bits 14–15 at 5); others reach none, and nothing raises bank 6 for the A-DSP yet. | A DSP waiting on another CTSI interrupt: bank 8, its serial port. | yes |
| `ngfxe-node-tiku::mail` | L1 | L2 | In LLE mode: the mail interrupts, the MCU's mailboxes' and the DSPs' one in their shared RAM, are raised from the rings' cursors by the UPP's rule, not by a register the silicon has (no code shows one); a cursor moved outside its ring raises nothing; which of the DSPs' two lines each way is "there is mail" is a reading. | A record posted and taken back in one run; mail raised at another moment than the silicon's. | yes |
| `ngfxe-node-tiku::sleep-answer` | L1 | L2 | In LLE mode: the C-DSP's awake flag, in the DSPs' shared RAM beside their mailbox, rings the A-DSP as a post does, and a DSP's acknowledge of that line answers its peer. The C-DSP waits for the answer before each deep sleep, its interrupts off. Derived from 05.50's code, not measured on a 6230: during a sound the A-DSP writes nothing else that could end the wait, and with no answer the start-up tune held the C-DSP 4.4 s and the phone lost the cell. | The C-DSP held at `0x0258A7`, or asleep before the A-DSP has seen its flag; a DSP taking the other's mail twice. | yes |
| `ngfxe-node-tiku::radio-calibration` | L1 | L2 | In LLE mode: the receive chain's level calibration and the transmit lead are the UPP boards' (the RF die is the 6220's part). | The bars' reading of the cell's level; a burst's timing at the network. | yes |
| `ngfxe-node-tiku::rxm` | L0 | L1 | The C-DSP: the RXM block (`+0x600`) is a latch block; no receive modem work is done. | A DSP waiting on it: a call, a received burst, a coded frame. | yes |
| `ngfxe-node-tiku::bif` | L0 | L1 | The BIF block (`+0xA00`) is a latch block. | A DSP waiting on it: a call, a received burst, a coded frame. | yes |
| `ngfxe-node-tiku::dsp-timing` | L1 | L2 | In LLE mode: the DSPs' waits use the UPP8M boards' numbers (NOR access and burst, shared RAM, instruction cache); TIKU's own memory timings are unread. | Anything timed by the DSPs' speed: when they report, how long a frame's work takes. | yes |
| `ngfxe-node-tiku::codec-sink` | L1 | L2 | In LLE mode: the codec interface runs its 8 kHz frames from its start, whether or not the UEME's converters are on, and the A-DSP's sound reaches the host through the node's mixer in mono (each of its five stereo pairs a frame folded to their mean); the microphone's sample goes in through the UPP's model of the UEME's microphone path (its input and gains), the UEME's other audio paths route nothing, and the registers past the codec's (`+0x40`–`+0x58`) are latches. | A stereo sound; a headset's microphone; the loudspeaker's level against the earpiece's. | yes |
| `ngfxe-node-tiku::rom.encrypt` | L0 | L1 | The boot ROM: the cipher's other block operation returns at once, the buffer unchanged, so a block kept through it reads back unchanged through `rom.decrypt`. | A block the part enciphered, read from a real phone or a die dumped from one. | yes |
<!-- DEBT-TABLE-END -->
