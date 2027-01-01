<!-- SPDX-License-Identifier: MPL-2.0 -->

# The phones

What ngfxe supports on each phone it runs, feature by feature, one section a phone. A new phone is added as a new
section of this page. [What runs today](../../README.md#what-runs-today) is the short version.
[The known limitations](known-limitations.md) say how each feature is simplified. The notes here link to their rows
rather than repeat them.

Tested means the gate runs a feature on the firmware builds named in the phone's section. The gate here is
`cargo xtask validate`, in its default and long tiers. It runs a scripted user pressing the phone's keys
(`tests/scenarios/scenarios.toml`) and the trials in `tests/tests/`. Nokia's other versions for these phones can be
built and started too, as *untested versions*.

Each feature is one of:

- works: tested, and it passes.
- partial: tested, with the gap the note names.
- not on this phone: the phone has no such part, or its firmware no such function.
- does not work: the phone offers it, but it fails in ngfxe. The note links why.
- untested: the gate does not run it on this phone. It may still work.

On this page:

- [On every phone](#on-every-phone)
- [Nokia 6220 (RH-20)](#nokia-6220-rh-20)
- [Nokia 6610i (RM-37)](#nokia-6610i-rm-37)
- [Nokia 3220 (RH-37)](#nokia-3220-rh-37)
- [Nokia 5140 (NPL-5)](#nokia-5140-npl-5)
- [Nokia 7250i (NHL-4JX)](#nokia-7250i-nhl-4jx)
- [Nokia 3100 (RH-19)](#nokia-3100-rh-19)
- [Nokia 8310 (NHM-7)](#nokia-8310-nhm-7)
- [Nokia 6020 (RM-30)](#nokia-6020-rm-30)
- [Nokia 1600 (RH-64)](#nokia-1600-rh-64)
- [Nokia 2300 (RM-4)](#nokia-2300-rm-4)
- [Nokia 1100 (RH-18)](#nokia-1100-rh-18)
- [Nokia 6230 (RH-12)](#nokia-6230-rh-12)
- [Nokia 7610 (RH-51)](#nokia-7610-rh-51)
- [Nokia 6600 (NHL-10)](#nokia-6600-nhl-10)
- [Nokia 9500 Communicator (RA-2)](#nokia-9500-communicator-ra-2)
- [Nokia 7710 (RM-12)](#nokia-7710-rm-12)

## On every phone

Only the 6230, the 7610, the 6600, the 9500 and the 7710 have [Bluetooth](../guide/running-ngfxe.md#bluetooth) and a
[memory card](../guide/phone-content.md#the-memory-card).

With the DSP's own code, the two apps give every phone with packet data coding scheme CS-4, more than twice as fast as
CS-1. A long download goes on three timeslots ([Data](known-limitations.md#by-feature)), on four with the 6230, the
9500 and the 7710 and on one with the 8310 and the 7610; a small page stays on one. The stand-in has CS-1 on one
timeslot, and so does the command line unless it names others (`--net cs=` and `--net slots=`).

What differs between the web app and the desktop app is the same on every phone. It is in the known limitations,
under [the web app and the desktop app](known-limitations.md#the-web-app-and-the-desktop-app).

In short, in the web app:

- Pages from the web and a Java app's own connections go through the site's gateway. On ngfxe.com, a Java app's
  `http://` and `socket://` go through, but its `datagram://` does not.
- PC tools reach the cable and infrared through [`ngfxe bridge`](../guide/running-ngfxe.md#bridge) on your computer.
- With the DSP's own code, a call's first seconds are slower on a page that is not cross-origin isolated.

The desktop app uses your computer's own connection, camera and microphone. Each phone's section says what is its own.

## Nokia 6220 (RH-20)

- Builds tested: 04.08 and 06.34.
- The DSP: its own code in full (LLE), the default, or the faster stand-in (HLE).
- The stand-in:
  - It has no speech codec: ngfxe plays a call's far end to the earpiece itself, your microphone is heard only as the
    echo test's echo, and the voice recorder records silence ([Speech in a call](known-limitations.md#by-feature),
    [Voice recorder](known-limitations.md#by-feature)).
  - In the `mms-out-stand-in` test, 04.08 fetches the echoed multimedia message immediately. On 06.34 the phone
    receives the notification and refuses the message about five minutes later
    ([Multimedia messages](known-limitations.md#by-feature)).
  - The network is reached message by message, with no measurement reports and no burst-timed battery sample
    ([Network](known-limitations.md#by-feature), [Battery](known-limitations.md#by-feature)).
- Most rows below are tested with the stand-in. The DSP's own code is tested on start-up, tones and melodies, speech
  and the speech server, GPRS, and the browser and Java over the air on both builds.
- Java: MIDP 1.0 and CLDC 1.0, as the firmware's User-Agent names them.
- The two apps: in the web app the stand-in is a second module, so switching to or from it restarts the phone. Under
  LLE, a page from a live site takes about 8 s in the web app.

| Feature | On the 6220 | Notes |
|---|---|---|
| Start-up, menus, keys and screen | works | switched off and on, a setting kept, an alarm that switches the phone on; the items of most main menus opened one by one; contacts, calendar, to-do list, notes, calculator, stopwatch, countdown and wallet used |
| Lights | works | the display's and the keypad's (04.08) |
| Vibra | untested | |
| Tones and ringtones | works | the phone's own synthesiser and sound bank; melodies played and stopped |
| Calls with voice | works | in, out and missed; the call register; voice tags ([Calls](known-limitations.md#by-feature), [Speech in a call](known-limitations.md#by-feature), [Network](known-limitations.md#by-feature)) |
| Text messages | works | received, read, written, replied to and deleted; templates; a business card sent |
| Multimedia messages | works | a picture message received and sent ([Multimedia messages](known-limitations.md#by-feature)) |
| The browser and GPRS | works | the operator's pages and pages from the web, with page conversion on and off, in both DSP modes; pages answered late (04.08). Under LLE the operator's home page takes about 6.5 s of the phone's time, a page from the web about 7 s. The operator's settings arrive over the air. No EDGE ([Data](known-limitations.md#by-feature)) |
| Java apps | works | the built-in games and apps; apps installed over the cable and by infrared; and over the air, from the operator and from a site with page conversion on and off, in both DSP modes |
| Camera | works | photos and portrait stills; video clips on 04.08. On 06.34 a clip records too, but the gate stops its run at a CPU check the clip does not depend on ([Camera](known-limitations.md#by-feature)) |
| FM radio | works | the tuner, a station found by search, heard with a headset plugged in ([FM radio](known-limitations.md#by-feature)) |
| Infrared | works | a picture sent from Gallery; a card and a picture received; content installed ([Infrared](known-limitations.md#by-feature)) |
| The cable (FBUS) and PC tools | works | gnokii and Gammu identify the phone, write and read the phonebook and read text messages; content installed ([FBUS cable](known-limitations.md#by-feature)) |
| Phone content | works | its files read from its flash memory, its contacts, messages, calendar and calls over the cable, all saved and exported; files put into its Gallery and deleted ([phone content](../guide/phone-content.md)) |
| SIM | works | the built-in test SIM, its PIN asked at power-on; contacts in SIM memory ([SIM](known-limitations.md#by-feature)) |
| Battery and charger | works | the charger plugged in ([Battery](known-limitations.md#by-feature)) |
| Accessories | works | a basic headset; a car kit and a loopset, fitted or plugged in while the phone runs ([Accessories](known-limitations.md#by-feature)) |
| Snapshots | works | restored exactly in a new process, mid-call and mid-erase too; only in the DSP mode they were taken in ([Snapshots, rewind, replays](known-limitations.md#by-feature)) |
| Rewind | works | the capture after a failure reaches the same failure again ([Snapshots, rewind, replays](known-limitations.md#by-feature)) |
| The phone's own extras | not on this phone | |

<!-- java-connections begin: Nokia 6220 -->

| Java's own connection | On the 6220 | Notes |
|---|---|---|
| `http://` | works | GET and POST, through the operator's HTTP proxy ([Java apps on the web](known-limitations.md#by-feature)) |
| `socket://` | works | |
| `datagram://` | not on this phone | the firmware refuses it |
| `https://` | not on this phone | |

<!-- java-connections end: Nokia 6220 -->

## Nokia 6610i (RM-37)

- Builds tested: 03.10, 04.10, 04.20 and 04.40.
- The DSP: its own code in full (LLE), the default, or the faster stand-in (HLE).
- The stand-in:
  - It has no speech codec: ngfxe plays a call's far end to the earpiece itself, and your microphone is heard only as
    the echo test's echo ([Speech in a call](known-limitations.md#by-feature)).
  - On 04.40 the phone never starts to fetch a multimedia message from the network
    ([Multimedia messages](known-limitations.md#by-feature)).
  - The network is reached message by message, with no measurement reports and no burst-timed battery sample
    ([Network](known-limitations.md#by-feature), [Battery](known-limitations.md#by-feature)).
- Most rows below are tested with the stand-in. The DSP's own code is tested on start-up, tones and melodies, speech,
  GPRS, and the browser and Java over the air on every build, and on multimedia messages on 04.40.
- Java: MIDP 1.0 and CLDC 1.0, as the firmware's User-Agent names them.
- The two apps: in the web app the stand-in is a second module, so switching to or from it restarts the phone.
- The browser keeps the pages it has opened, also while the phone is off. After page conversion is switched on or off it
  shows such a page as it was, until you clear them on the phone: *Services*, *Clear the cache*.
- The phone has no voice recorder, voice tags or video recording.

| Feature | On the 6610i | Notes |
|---|---|---|
| Start-up, menus, keys and screen | works | switched off and on, a setting kept, an alarm that switches the phone on; on 03.10 the items of most main menus opened one by one, and the built-in apps used |
| Lights | works | the display's and the keypad's (03.10) |
| Vibra | works | the start-up tune's two runs followed in the web app (04.40); the other builds untested |
| Tones and ringtones | works | the phone's own synthesiser and sound bank; melodies played and stopped |
| Calls with voice | works | in and out; the call register and missed calls (03.10) ([Calls](known-limitations.md#by-feature), [Speech in a call](known-limitations.md#by-feature), [Network](known-limitations.md#by-feature)) |
| Text messages | works | received, read and written; on 03.10 also replied to, deleted, templates and a business card |
| Multimedia messages | works | a picture message received and sent (04.40); the other builds untested |
| The browser and GPRS | works | the operator's pages and pages from the web, with page conversion on and off, in both DSP modes; pages answered late (04.40). Under LLE the operator's home page takes about 3.8 s of the phone's time. The operator's settings arrive over the air. The phone has no EDGE |
| Java apps | works | the built-in games, and on 03.10 its apps; apps installed over the cable and by infrared; and over the air, from the operator and from a site with page conversion on and off, in both DSP modes |
| Camera | works | photos ([Camera](known-limitations.md#by-feature)) |
| FM radio | works | the tuner and a station found by search (03.10); heard with a headset plugged in on every build ([FM radio](known-limitations.md#by-feature)) |
| Infrared | works | a card and a picture received (the picture into a Gallery folder, as PC Suite sends one); a contact's business card sent; content installed. Gallery's *Send* makes a multimedia message on this phone ([Infrared](known-limitations.md#by-feature)) |
| The cable (FBUS) and PC tools | works | gnokii and Gammu identify the phone, write and read the phonebook and read text messages; content installed ([FBUS cable](known-limitations.md#by-feature)) |
| Phone content | works | its files read from its flash memory, its contacts, messages, calendar and calls over the cable (04.40), all saved and exported; files put into its Gallery and deleted (04.40) ([phone content](../guide/phone-content.md)) |
| SIM | works | the built-in test SIM, its PIN asked at power-on; contacts in SIM memory (03.10) ([SIM](known-limitations.md#by-feature)) |
| Battery and charger | works | the charger plugged in ([Battery](known-limitations.md#by-feature)) |
| Accessories | works | a basic headset; a car kit and a loopset, fitted or plugged in while the phone runs ([Accessories](known-limitations.md#by-feature)) |
| Snapshots | works | restored exactly in a new process, mid-call and mid-erase too (03.10); only in the DSP mode they were taken in ([Snapshots, rewind, replays](known-limitations.md#by-feature)) |
| Rewind | works | the capture after a failure reaches the same failure again (03.10) ([Snapshots, rewind, replays](known-limitations.md#by-feature)) |
| The phone's own extras | not on this phone | |

<!-- java-connections begin: Nokia 6610i -->

| Java's own connection | On the 6610i | Notes |
|---|---|---|
| `http://` | works | by WSP, through the operator's gateway |
| `socket://` | works | |
| `datagram://` | not on this phone | |
| `https://` | not on this phone | |

<!-- java-connections end: Nokia 6610i -->

## Nokia 3220 (RH-37)

- Build tested: 06.22. ngfxe also knows builds 03.30 and 04.94, untested.
- The DSP: its own code in full (LLE), the only mode. The stand-in does not run this phone's DSP program.
- Java: MIDP 2.0 and CLDC 1.1, as the firmware's User-Agent names them.
- The two apps: a Java app's socket works in the web app too, through the site's gateway.

| Feature | On the 3220 | Notes |
|---|---|---|
| Start-up, menus, keys and screen | works | switched off and on, a setting kept, an alarm that switches the phone on; the main menus and their lists; the Left and Right keys on the sides |
| Lights | works | the display's, the keypad's and the ten grip lights, which flash for calls and messages and to a ringing tone's beat |
| Vibra | untested | |
| Tones and ringtones | works | the phone's own synthesiser and sound bank; a melody played and stopped |
| Calls with voice | works | in and out ([Calls](known-limitations.md#by-feature), [Speech in a call](known-limitations.md#by-feature), [Network](known-limitations.md#by-feature)) |
| Text messages | works | received, read and written |
| Multimedia messages | works | a picture message received and sent |
| The browser and GPRS | works | the operator's pages and pages from the web, with page conversion on and off. The operator's home page takes about 4.5 s of the phone's time. The operator's settings arrive over the air. No EDGE ([Data](known-limitations.md#by-feature)) |
| Java apps | works | the built-in games; apps installed over the cable; and over the air, from the operator and from a site with page conversion on and off; the Fun Shell's app installed from the cover |
| Camera | works | photos, and video clips recorded and played back ([Camera](known-limitations.md#by-feature)) |
| FM radio | not on this phone | |
| Infrared | not on this phone | |
| The cable (FBUS) and PC tools | works | gnokii and Gammu identify the phone, write and read the phonebook and read text messages; content installed ([FBUS cable](known-limitations.md#by-feature)) |
| Phone content | works | its files read from its flash memory, its contacts, messages, calendar and calls over the cable, all saved and exported; files put into its Gallery and deleted ([phone content](../guide/phone-content.md)) |
| SIM | works | the built-in test SIM, its PIN asked at power-on ([SIM](known-limitations.md#by-feature)) |
| Battery and charger | works | the charger plugged in ([Battery](known-limitations.md#by-feature)) |
| Accessories | works | a basic headset; a car kit and a loopset, fitted or plugged in while the phone runs ([Accessories](known-limitations.md#by-feature)) |
| Snapshots | works | restored exactly in a new process, mid-call and mid-erase too, and while the phone reads its cover ([Snapshots, rewind, replays](known-limitations.md#by-feature)) |
| Rewind | works | the capture after a failure reaches the same failure again ([Snapshots, rewind, replays](known-limitations.md#by-feature)) |
| The phone's own extras | partial | the Fun Shell cover: found, powered, read and linked, and its Java app installed; not its own software, its lights or its motion sensor ([Functional covers](known-limitations.md#by-feature)) |

<!-- java-connections begin: Nokia 3220 -->

| Java's own connection | On the 3220 | Notes |
|---|---|---|
| `http://` | works | straight to the site, not through the operator's proxy ([Java apps on the web](known-limitations.md#by-feature)) |
| `socket://` | works | |
| `datagram://` | works | not in the web app on ngfxe.com |
| `https://` | does not work in practice | today's sites refuse its old encryption, or the phone refuses their certificate ([Java's `https://`](known-limitations.md#by-feature)) |

<!-- java-connections end: Nokia 3220 -->

## Nokia 5140 (NPL-5)

- Build tested: 03.17.
- The DSP: its own code in full (LLE), the only mode. The stand-in does not run this phone's DSP program.
- Java: MIDP 2.0 and CLDC 1.1, as the firmware's User-Agent names them.
- The two apps: the compass's heading and the thermometer's temperature are set in the phone's configuration, under
  *Sensors*. Two push-to-talk phones are linked only from the command line (`ngfxe run --poc-link`).

| Feature | On the 5140 | Notes |
|---|---|---|
| Start-up, menus, keys and screen | works | switched off and on, a setting kept, an alarm that switches the phone on; the main menus and their lists |
| Lights | works | the display's and the keypad's, and the torch |
| Vibra | untested | |
| Tones and ringtones | works | the phone's own synthesiser and sound bank; a melody played and stopped |
| Calls with voice | works | in and out. The speech is the phone's own DSP code, not checked bit for bit against the standard's test sequences as on the 6220, 6610i and 3220 ([Calls](known-limitations.md#by-feature), [Speech in a call](known-limitations.md#by-feature), [Network](known-limitations.md#by-feature)) |
| Text messages | works | received, read and written |
| Multimedia messages | works | a picture message received and sent |
| The browser and GPRS | works | the operator's pages and pages from the web, with page conversion on and off. The operator's home page takes about 4.2 s of the phone's time. The operator's settings arrive over the air. No EDGE ([Data](known-limitations.md#by-feature), [Data connections](known-limitations.md#by-feature)) |
| Java apps | works | the built-in games; apps installed over the cable and by infrared; and over the air, from the operator and from a site with page conversion on and off |
| Camera | works | photos, one at a time, with the self-timer or as an image sequence, and video clips recorded and played back; *Night mode* lights only the viewfinder, as the phone's software has it ([Camera](known-limitations.md#by-feature)) |
| FM radio | works | a station found by search, heard with a headset plugged in ([FM radio](known-limitations.md#by-feature)) |
| Infrared | works | a picture sent from Gallery; a card and a picture received; content installed ([Infrared](known-limitations.md#by-feature)) |
| The cable (FBUS) and PC tools | works | gnokii and Gammu identify the phone, write and read the phonebook and read text messages; content installed ([FBUS cable](known-limitations.md#by-feature)) |
| Phone content | works | its files read from its flash memory, its contacts, messages, calendar and calls over the cable, all saved and exported; files put into its Gallery and deleted ([phone content](../guide/phone-content.md)) |
| SIM | works | the built-in test SIM, its PIN asked at power-on ([SIM](known-limitations.md#by-feature)) |
| Battery and charger | works | the charger plugged in ([Battery](known-limitations.md#by-feature)) |
| Accessories | works | a basic headset; a car kit and a loopset, fitted or plugged in while the phone runs ([Accessories](known-limitations.md#by-feature)) |
| Snapshots | works | restored exactly in a new process, mid-call and mid-erase too ([Snapshots, rewind, replays](known-limitations.md#by-feature)) |
| Rewind | works | the capture after a failure reaches the same failure again ([Snapshots, rewind, replays](known-limitations.md#by-feature)) |
| The phone's own extras | partial | the torch, the compass and the thermometer work; push-to-talk works with the emulated operator's service ([Push-to-talk](known-limitations.md#by-feature)); the GPS shell is linked, and its app installs over the air, but it gives no GPS answers ([Functional covers](known-limitations.md#by-feature)) |

<!-- java-connections begin: Nokia 5140 -->

| Java's own connection | On the 5140 | Notes |
|---|---|---|
| `http://` | works | GET and POST, through the operator's HTTP proxy ([Java apps on the web](known-limitations.md#by-feature)) |
| `socket://` | works | |
| `datagram://` | works | not in the web app on ngfxe.com |
| `https://` | does not work in practice | today's sites refuse its old encryption, or the phone refuses their certificate ([Java's `https://`](known-limitations.md#by-feature)) |

<!-- java-connections end: Nokia 5140 -->

## Nokia 7250i (NHL-4JX)

- Build tested: 05.41.
- The DSP: its own code in full (LLE), the only mode. The stand-in does not run this phone's DSP program.
- Java: MIDP 1.0 and CLDC 1.0, as the firmware's User-Agent names them.
- The browser keeps the pages it has opened, also while the phone is off. After page conversion is switched on or off it
  shows such a page as it was, until you clear them on the phone: *Services*, *Clear the cache*.
- The two apps: nothing of its own beyond what every phone has.

| Feature | On the 7250i | Notes |
|---|---|---|
| Start-up, menus, keys and screen | works | switched off and on, a setting kept, an alarm that switches the phone on; the main menus and their lists |
| Lights | works | the display's and the keypad's |
| Vibra | untested | |
| Tones and ringtones | works | the phone's own synthesiser and sound bank; a melody played and stopped |
| Calls with voice | works | in and out. The speech is the phone's own DSP code, not checked bit for bit against the standard's test sequences as on the 6220, 6610i and 3220 ([Calls](known-limitations.md#by-feature), [Speech in a call](known-limitations.md#by-feature), [Network](known-limitations.md#by-feature)) |
| Text messages | works | received, read and written |
| Multimedia messages | works | a picture message received and sent |
| The browser and GPRS | works | the operator's pages and pages from the web, with page conversion on and off. The operator's home page takes about 3.8 s of the phone's time. The operator's settings arrive over the air. The phone has no EDGE |
| Java apps | works | the built-in games; apps installed over the cable; and over the air, from the operator and from a site with page conversion on and off. Installing by infrared is untested |
| Camera | works | photos; video clips untested ([Camera](known-limitations.md#by-feature)) |
| FM radio | works | a station found by search, heard with a headset plugged in ([FM radio](known-limitations.md#by-feature)) |
| Infrared | works | a card and a picture received; a contact's business card sent ([Infrared](known-limitations.md#by-feature)) |
| The cable (FBUS) and PC tools | works | gnokii and Gammu identify the phone, write and read the phonebook and read text messages ([FBUS cable](known-limitations.md#by-feature)) |
| Phone content | works | its files read from its flash memory, its contacts, messages, calendar and calls over the cable, all saved and exported; files put into its Gallery and deleted ([phone content](../guide/phone-content.md)) |
| SIM | works | the built-in test SIM, its PIN asked at power-on ([SIM](known-limitations.md#by-feature)) |
| Battery and charger | works | the charger plugged in ([Battery](known-limitations.md#by-feature)) |
| Accessories | works | a basic headset; a car kit and a loopset, fitted or plugged in while the phone runs ([Accessories](known-limitations.md#by-feature)) |
| Snapshots | works | restored exactly in a new process, mid-call and mid-erase too ([Snapshots, rewind, replays](known-limitations.md#by-feature)) |
| Rewind | works | the capture after a failure reaches the same failure again ([Snapshots, rewind, replays](known-limitations.md#by-feature)) |
| The phone's own extras | not on this phone | |

<!-- java-connections begin: Nokia 7250i -->

| Java's own connection | On the 7250i | Notes |
|---|---|---|
| `http://` | works | by WSP, through the operator's gateway |
| `socket://` | works | |
| `datagram://` | not on this phone | |
| `https://` | not on this phone | |

<!-- java-connections end: Nokia 7250i -->

## Nokia 3100 (RH-19)

- Builds tested: 03.10 and 06.31.
- Sold as the Nokia 3120 too: the same type, RH-19, and the same builds. ngfxe shows the 3100's picture for both.
- The DSP: its own code in full (LLE), the only mode. The stand-in does not run this phone's DSP program.
- Java: MIDP 1.0 and CLDC 1.0, as the firmware's User-Agent names them. On 03.10 a Java app's Connect via starts at
  Default, which names no settings: set it to the operator's set (Options › Connect via › Application) before the
  app goes online, or its connections fail at once.
- The browser keeps the pages it has opened, also while the phone is off. After page conversion is switched on or off it
  shows such a page as it was, until you clear them on the phone: *Services*, *Clear the cache*.
- The two apps: nothing of its own beyond what every phone has.

| Feature | On the 3100 | Notes |
|---|---|---|
| Start-up, menus, keys and screen | works | switched off and on, a setting kept, an alarm that switches the phone on; the main menu's items one by one; a picture opened from Gallery |
| Lights | works | the display's and the keypad's, lit together |
| Vibra | works | the vibrating alert through an incoming call, in pulses with the ringing tone |
| Tones and ringtones | works | the phone's own synthesiser; a melody played and stopped |
| Calls with voice | works | in and out, cleared at either end; the echo test and music on hold ([Calls](known-limitations.md#by-feature), [Speech in a call](known-limitations.md#by-feature), [Network](known-limitations.md#by-feature)) |
| Text messages | works | received and read; written and sent |
| Multimedia messages | works | a picture message received and shown; one written with a picture from Gallery, sent, and its echo received |
| The browser and GPRS | works | the operator's settings over the air, saved and read back; the operator's home page, and a page of today's web through its gateway; pages from the web with page conversion on and off |
| Java apps | works | the built-in games; over the air, from the operator and from a site with page conversion on and off; a game installed over the cable |
| Camera | not on this phone | the Nokia Fun Camera plugs into its Pop-Port and is not emulated ([Pop-Port camera and radio](known-limitations.md#by-feature)) |
| FM radio | not on this phone | an FM radio headset plugs into its Pop-Port and is not emulated ([Pop-Port camera and radio](known-limitations.md#by-feature)) |
| Infrared | not on this phone | |
| The cable (FBUS) and PC tools | works | gnokii and Gammu identify the phone, write and read the phonebook and read text messages; content installed: a Java game, a picture and a tone ([FBUS cable](known-limitations.md#by-feature)) |
| Phone content | works | its files read from its flash memory, its contacts, messages, calendar and calls over the cable, all saved and exported; files put into its Gallery and deleted ([phone content](../guide/phone-content.md)) |
| SIM | works | the built-in test SIM, its PIN asked at power-on ([SIM](known-limitations.md#by-feature)) |
| Battery and charger | works | the charger plugged in ([Battery](known-limitations.md#by-feature)) |
| Accessories | works | a basic headset plugged in while the phone runs: its icon, and its settings under Enhancement settings ([Accessories](known-limitations.md#by-feature)) |
| Snapshots | works | restored exactly in a new process, mid-call and mid-erase too ([Snapshots, rewind, replays](known-limitations.md#by-feature)) |
| Rewind | works | the capture after a failure reaches the same failure again ([Snapshots, rewind, replays](known-limitations.md#by-feature)) |
| The phone's own extras | not on this phone | |

<!-- java-connections begin: Nokia 3100 -->

| Java's own connection | On the 3100 | Notes |
|---|---|---|
| `http://` | works | by WSP, through the operator's gateway |
| `socket://` | not on this phone | the firmware refuses it |
| `datagram://` | not on this phone | |
| `https://` | not on this phone | the firmware refuses it |

<!-- java-connections end: Nokia 3100 -->

## Nokia 8310 (NHM-7)

- Build tested: 06.20, with its Euro-C languages: English, German, French, Italian, Dutch, Spanish, Turkish and
  Portuguese. The installer's other 15 language packs can be built too, as *untested variants*.
- The installer of the older 06.04 builds too, as an *untested version*: it reaches its standby screen and its menus.
- Sold as the Nokia 6500 too: the same type, NHM-7, shown as the Nokia 8310.
- The DSP: its own code in full (LLE), the only mode. The stand-in does not run this phone's DSP program.
- The screen: 84 × 48 dots, black and white, each dot taller than wide. It looks as the real one does: pale blue with
  dark blue dots while its light is on, a light grey-green with near-black dots while it is off, and empty when the
  phone is switched off. The two apps draw the grid between the dots, their shadow and the grain of the glass too, as
  strongly as you choose, unless [*Realistic LCD*](../guide/running-ngfxe.md#skins) is off. Their *Screenshot* shows the
  screen lit and flat. A screenshot from the command line is the plain 84 × 48 dots.
- The browser is a WAP one: it opens WML pages of up to 2,800 octets. So that most sites open, a new 8310 in the two
  apps starts with *Convert pages to be viewable on the phone* on (*Configuration*, *Network*). A long page, or one of
  many lines and links, comes in parts, each ending in a link to the next, and pictures come in black and white, no
  wider than the screen. With it off the phone answers most sites with *File format unknown* or *File too large to be
  loaded*, and a WAP page of about a hundred lines or links can stop it, as its memory is full then.
- The browser keeps the pages it has opened, also while the phone is off. After page conversion is switched on or off it
  shows such a page as it was, until you clear them on the phone: *Services*, *Clear the cache*.
- The headset has a socket of its own beside the charger's.
- The two apps leave out what it cannot do: multimedia messages, Java apps and the camera. *Install content…* takes
  business cards alone, over infrared.
- It has no file system. While it runs, *Phone content* has its contacts, messages, calendar, to-do list and calls.

| Feature | On the 8310 | Notes |
|---|---|---|
| Start-up, menus, keys and screen | works | switched off and on, a setting kept, an alarm; the main menus and their lists; the side keys for the volume |
| Lights | works | the display's and the keypad's, lit together and fading in and out |
| Vibra | works | with an incoming call, a text message and an alarm |
| Tones and ringtones | works | the buzzer; the phone's own ringing tones played and stopped, at each of the five volumes. New ones come in a text message ([Text messages](known-limitations.md#by-feature)) |
| Calls with voice | works | in and out; the echo test ([Calls](known-limitations.md#by-feature), [Speech in a call](known-limitations.md#by-feature), [Network](known-limitations.md#by-feature)) |
| Text messages | works | received, read and written; a longer text arrives as one message for each part; picture messages, ringtones, logos, business cards and other special texts ([Text messages](known-limitations.md#by-feature)) |
| Multimedia messages | not on this phone | |
| The browser and GPRS | works | the operator's settings over the air; the operator's home page, a typed address and pages from the web, with page conversion on and off. With no time set, it asks for the time and the date the first time |
| Java apps | not on this phone | |
| Camera | not on this phone | |
| FM radio | works | stations found by search, heard with a headset plugged in; one saved and called up by its digit; its volume by the side keys, in ten steps ([FM radio](known-limitations.md#by-feature)) |
| Infrared | works | a card received and a card sent ([Infrared](known-limitations.md#by-feature)) |
| The cable (FBUS) and PC tools | works | gnokii and Gammu identify the phone, write and read the phonebook and read text messages ([FBUS cable](known-limitations.md#by-feature)) |
| Phone content | works | its contacts, messages, calendar, to-do list and calls over the cable, all saved and exported; the phone has no files ([phone content](../guide/phone-content.md)) |
| SIM | works | the built-in test SIM, its PIN asked at power-on ([SIM](known-limitations.md#by-feature)) |
| Battery and charger | works | the charger plugged in ([Battery](known-limitations.md#by-feature)) |
| Accessories | works | a basic headset plugged in while the phone runs; its button answers and ends a call |
| Snapshots | works | restored exactly in a new process ([Snapshots, rewind, replays](known-limitations.md#by-feature)) |
| Rewind | works | the capture after a failure reaches the same failure again ([Snapshots, rewind, replays](known-limitations.md#by-feature)) |
| The phone's own extras | works | the voice recorder; a saved voice tag dials its number, and a voice command switches the profile |

## Nokia 6020 (RM-30)

- Build tested: 05.22. The installer of 03.52, its first firmware, builds too, marked *not fully tested*: most of its
  scenarios pass, but its theme's screen saver comes on after some seconds at rest.
- The DSP: its own code in full (LLE), the only mode. The stand-in does not run this phone's DSP program.
- Java: MIDP 2.0 and CLDC 1.1, as the firmware's User-Agent names them.
- The two apps: the push-to-talk key is on the phone's side; click it there.

| Feature | On the 6020 | Notes |
|---|---|---|
| Start-up, menus, keys and screen | works | switched off and on, a setting kept, an alarm that switches the phone on; the main menus and their lists; the volume keys in a call and the push-to-talk key, on the sides |
| Lights | works | the display's and the keypad's |
| Vibra | works | the vibrating alert through an incoming call, in pulses with the ringing tone |
| Tones and ringtones | works | the phone's own synthesiser and sound bank; a melody played and stopped |
| Calls with voice | works | in and out; the echo test and music on hold ([Calls](known-limitations.md#by-feature), [Speech in a call](known-limitations.md#by-feature), [Network](known-limitations.md#by-feature)) |
| Text messages | works | received, read and written |
| Multimedia messages | works | a picture message received and sent |
| The browser and GPRS | works | the operator's pages and pages from the web, with page conversion on and off. The operator's home page takes about 4.4 s of the phone's time. The operator's settings arrive over the air. No EDGE ([Data](known-limitations.md#by-feature)) |
| Java apps | works | the built-in games; apps installed over the cable; and over the air, from the operator and from a site with page conversion on and off |
| Camera | works | photos, and video clips recorded and played back ([Camera](known-limitations.md#by-feature)) |
| FM radio | not on this phone | |
| Infrared | works | a picture sent from Gallery; a card and a picture received; files put into its inbox. PC tools' folder browsing sees its Gallery alone ([Infrared](known-limitations.md#by-feature)) |
| The cable (FBUS) and PC tools | works | content installed; its contacts, messages, calendar and calls read ([FBUS cable](known-limitations.md#by-feature)) |
| Phone content | works | its files read from its flash memory, its contacts, messages, calendar and calls over the cable, all saved and exported; files put into its Gallery and deleted ([phone content](../guide/phone-content.md)) |
| SIM | works | the built-in test SIM, its PIN asked at power-on ([SIM](known-limitations.md#by-feature)) |
| Battery and charger | works | the charger plugged in ([Battery](known-limitations.md#by-feature)) |
| Accessories | works | a basic headset; a car kit and a loopset, fitted or plugged in while the phone runs ([Accessories](known-limitations.md#by-feature)) |
| Snapshots | works | restored exactly in a new process, mid-call and mid-erase too ([Snapshots, rewind, replays](known-limitations.md#by-feature)) |
| Rewind | works | the capture after a failure reaches the same failure again ([Snapshots, rewind, replays](known-limitations.md#by-feature)) |
| The phone's own extras | works | push-to-talk with the emulated operator's service ([Push-to-talk](known-limitations.md#by-feature)) |

<!-- java-connections begin: Nokia 6020 -->

| Java's own connection | On the 6020 | Notes |
|---|---|---|
| `http://` | works | straight to the site, not through the operator's proxy ([Java apps on the web](known-limitations.md#by-feature)) |
| `socket://` | works | |
| `datagram://` | works | not in the web app on ngfxe.com |
| `https://` | does not work in practice | today's sites refuse its old encryption, or the phone refuses their certificate ([Java's `https://`](known-limitations.md#by-feature)) |

<!-- java-connections end: Nokia 6020 -->

## Nokia 1600 (RH-64)

- Build tested: 07.02.
- The DSP: its own code in full (LLE), the only mode. The stand-in does not run this phone's DSP program.
- The screen: colour, 98 × 70 dots. Nokia gave its size as 96 × 68, but 07.02 draws on all 98 × 70, and ngfxe shows
  them all.
- Its End key is its power key too: held, it switches the phone off, and held again, on. It has no volume keys.
- Its ringing and message tones are made by its main processor and played through its loudspeaker's amplifier, about
  as loud as the 6610i's ([the table](known-limitations.md#the-table)).
- It has no browser, packet data, multimedia messages, Java or files. The two apps leave out what it cannot do: the
  internet row and the settings sent over the air, multimedia messages, Java apps, *Install content…* and the camera.
- Its skin has two looks: Nokia's silver front, and *Silver, worn*, a used 1600 photographed by DYVER.

| Feature | On the 1600 | Notes |
|---|---|---|
| Start-up, menus, keys and screen | works | switched off and on, a setting kept (the language), an alarm that switches the phone on; every main-menu item and the lists under it; Snake Xenzia started, turned and paused |
| Lights | works | the display's and the keypad's, lit together |
| Vibra | untested | |
| Tones and ringtones | partial | the start-up beep's tone as its DSP makes it; the start-up tune, its ringing tone Wakeup, made by its main processor in a run of the phone |
| Calls with voice | works | in and out, cleared at either end; the echo test and music on hold ([Calls](known-limitations.md#by-feature), [Speech in a call](known-limitations.md#by-feature), [Network](known-limitations.md#by-feature)) |
| Text messages | works | received and read; written with predictive text and sent |
| Multimedia messages | not on this phone | |
| The browser and GPRS | not on this phone | |
| Java apps | not on this phone | |
| Camera | not on this phone | |
| FM radio | not on this phone | |
| Infrared | not on this phone | |
| The cable (FBUS) and PC tools | partial | gnokii and Gammu identify the phone, and gnokii writes and reads the phonebook. The phone refuses a PC's request for its message folders, so its messages cannot be read ([FBUS cable](known-limitations.md#by-feature)) |
| Phone content | partial | its own contacts over the cable, saved and exported; its firmware gives a PC no SIM card contacts, calls, messages or calendar ([the cable](known-limitations.md#by-feature)); the phone has no files ([phone content](../guide/phone-content.md)) |
| SIM | works | the built-in test SIM, its PIN asked at power-on ([SIM](known-limitations.md#by-feature)) |
| Battery and charger | works | the charger plugged in ([Battery](known-limitations.md#by-feature)) |
| Accessories | untested | |
| Snapshots | partial | its tests start from a snapshot of the idle phone, restored in a new process; one taken mid-call is not tested ([Snapshots, rewind, replays](known-limitations.md#by-feature)) |
| Rewind | untested | |
| The phone's own extras | untested | |

## Nokia 2300 (RM-4)

- Build tested: 08.11, with its Euro AE languages: English, French, German and Italian.
- The DSP: its own code in full (LLE), the only mode. The stand-in does not run this phone's DSP program.
- The screen: 96 × 65 dots, black and white, each dot a little taller than wide. Its dots are dark on a warm white
  while its light is on, and on a grey-green while it is off, as photos of real phones show it. The two apps draw the
  grid between the dots, their shadow and the grain of the glass too, unless
  [*Realistic LCD*](../guide/running-ngfxe.md#skins) is off.
- It has no soft keys. The Navi key under the display confirms, calls and answers; C clears, goes back and, held,
  returns to the idle screen. The computer's keys for the soft keys and the call keys press these two.
- Its ringing and message tones are made by its main processor and played through its loudspeaker's amplifier, about
  as loud as the 6610i's ([the table](known-limitations.md#the-table)). It has no buzzer.
- It beeps once as it starts and plays no tune, as its own software asks
  ([the 2300's start-up sound](../architecture/families/upp.md#the-2300s-start-up-sound)).
- It has no browser, packet data, multimedia messages, Java or files. The two apps leave out what it cannot do: the
  internet row and the settings sent over the air, multimedia messages, Java apps, *Install content…* and the camera.
- The headset has a socket of its own.
- Its skin is Nokia's white front, from the picture in its user guide for China.

| Feature | On the 2300 | Notes |
|---|---|---|
| Start-up, menus, keys and screen | works | switched off and on, a setting kept (the language), an alarm set; every main-menu item opened; Snake II started, turned and paused; 30 minutes of idle and menu use |
| Lights | works | the display's and the keypad's, lit together |
| Vibra | untested | |
| Tones and ringtones | partial | the start-up sound is one short beep, as its DSP makes it, and its firmware asks for no tune; a call's ringing tone made by its main processor in a run of the phone |
| Calls with voice | works | in and out, cleared at either end; the echo test and music on hold ([Calls](known-limitations.md#by-feature), [Speech in a call](known-limitations.md#by-feature), [Network](known-limitations.md#by-feature)) |
| Text messages | works | received and read; written with predictive text and sent |
| Multimedia messages | not on this phone | |
| The browser and GPRS | not on this phone | |
| Java apps | not on this phone | |
| Camera | not on this phone | |
| FM radio | works | the tuner opens on the first station and plays it, and a search finds the next, heard with a headset plugged in ([FM radio](known-limitations.md#by-feature)) |
| Infrared | not on this phone | |
| The cable (FBUS) and PC tools | partial | gnokii identifies the phone one request at a time and writes and reads the phonebook. Gammu 1.42, left to find the model itself, does not know RM-4 and stops at the identify. The phone keeps no message folders a PC can read, and its cable has no modem commands ([the 2300's limits](known-limitations.md#the-nokia-2300), [FBUS cable](known-limitations.md#by-feature)) |
| Phone content | partial | its own contacts over the cable, saved and exported; its firmware gives a PC no SIM card contacts, calls, messages or calendar ([the cable](known-limitations.md#by-feature)); the phone has no files ([phone content](../guide/phone-content.md)) |
| SIM | works | the built-in test SIM, its PIN asked at power-on ([SIM](known-limitations.md#by-feature)) |
| Battery and charger | works | the charger plugged in ([Battery](known-limitations.md#by-feature)) |
| Accessories | works | a basic headset plugged in and taken out while the phone runs |
| Snapshots | partial | its tests start from a snapshot of the idle phone, restored in a new process; one taken mid-call is not tested ([Snapshots, rewind, replays](known-limitations.md#by-feature)) |
| Rewind | untested | |
| The phone's own extras | untested | |

## Nokia 1100 (RH-18)

- Build tested: 08.11, with its Euro AE languages: English, French, German and Italian.
- The DSP: its own code in full (LLE), the only mode. The stand-in does not run this phone's DSP program.
- The screen: 96 × 65 dots, black and white, each dot a little taller than wide. Its dots are dark on a yellow-green
  while its light is on, as Nokia's pictures of the phone show it, and on a grey-green while it is off. The two apps
  draw the grid between the dots, their shadow and the grain of the glass too, unless
  [*Realistic LCD*](../guide/running-ngfxe.md#skins) is off.
- It has no soft keys. The Menu key under the display confirms, calls and answers; C clears, goes back and, held,
  returns to the idle screen. The computer's keys for the soft keys and the call keys press these two.
- Its ringing and message tones play on its buzzer. Its ringing volume 5 sounds as volume 4, as its own software sets
  them ([the 1100's buzzer](../architecture/families/upp.md#the-1100s-buzzer)).
- Its torch, a white LED on its top edge, lights from the Extras menu, from C at the idle screen and from a call's
  options ([the 1100's lights](../architecture/families/upp.md#the-1100s-lights)). Its skin shows it on that edge.
- It has no browser, packet data, multimedia messages, Java, files, FM radio or infrared. The two apps leave out what
  it cannot do.
- The headset has a socket of its own.
- Its skin is Nokia's press photograph of the front, with a charcoal rim and a light grey face.

| Feature | On the 1100 | Notes |
|---|---|---|
| Start-up, menus, keys and screen | works | switched off and on, a setting kept (the language), an alarm set; every main-menu item opened; Snake II started, turned and paused; 30 minutes of idle and menu use |
| Lights | works | the display's and the keypad's, lit together; the torch, lit each of the five ways its user guide gives |
| Vibra | works | it pulses with the ringing tone while a call rings |
| Tones and ringtones | partial | a call's ringing tone on the buzzer ([the table](known-limitations.md#the-table)) |
| Calls with voice | works | in and out, cleared at either end; the echo test and music on hold ([Calls](known-limitations.md#by-feature), [Speech in a call](known-limitations.md#by-feature), [Network](known-limitations.md#by-feature)) |
| Text messages | works | received and read; written and sent |
| Multimedia messages | not on this phone | |
| The browser and GPRS | not on this phone | |
| Java apps | not on this phone | |
| Camera | not on this phone | |
| FM radio | not on this phone | |
| Infrared | not on this phone | |
| The cable (FBUS) and PC tools | partial | Gammu 1.42 identifies the phone. gnokii identifies it one request at a time and writes and reads the phonebook. The phone keeps no message folders a PC can read, and its cable has no modem commands ([the 1100's limits](known-limitations.md#the-nokia-1100), [FBUS cable](known-limitations.md#by-feature)) |
| Phone content | partial | its own contacts over the cable, saved and exported; its firmware gives a PC no SIM card contacts, calls, messages or calendar ([the cable](known-limitations.md#by-feature)); the phone has no files ([phone content](../guide/phone-content.md)) |
| SIM | works | the built-in test SIM, its PIN asked at power-on ([SIM](known-limitations.md#by-feature)) |
| Battery and charger | works | the charger plugged in ([Battery](known-limitations.md#by-feature)) |
| Accessories | works | a basic headset plugged in and taken out while the phone runs |
| Snapshots | partial | its tests start from a snapshot of the idle phone, restored in a new process; one taken mid-call is not tested ([Snapshots, rewind, replays](known-limitations.md#by-feature)) |
| Rewind | untested | |
| The phone's own extras | partial | the torch; the calculator and the others untested |

## Nokia 6230 (RH-12)

- Build tested: 05.50, on the board HWID 0660. The boards 0700 and 0720 can be built too.
- The chip: TIKU, with two DSPs. Both run their own code in full (LLE), the only mode.
- What it lacks here is in [the 6230's limits](known-limitations.md#the-nokia-6230).
- The screen: colour, 128 × 128 dots.
- It needs more of your computer than the phones above, and a second processor core where the browser gives one
  ([Speed](known-limitations.md#by-feature)).
- Its memory card lies under its battery. A new phone has an empty one of 32 MB
  ([the memory card](../guide/phone-content.md#the-memory-card)).
- A new phone takes its time and date from the network ([date and time](../guide/running-ngfxe.md#date-and-time)).
- Its flash image is two files with one name, its NOR and its NAND, which holds the Gallery.
- Its skin is Nokia's press photograph of the front, in graphite.

| Feature | On the 6230 | Notes |
|---|---|---|
| Start-up, menus, keys and screen | works | switched off and on, a setting kept, an alarm that switches the phone on; the items of every main menu opened one by one; contacts, calendar, to-do list, notes, calculator, stopwatch, countdown and wallet used |
| Lights | works | the display's and the keypad's |
| Vibra | works | on while a call rings |
| Tones and ringtones | works | the phone's own synthesiser and sound bank; melodies played and stopped; a melody as the ringing tone |
| Calls with voice | works | in, out and missed; the call register; a second call held and swapped, call divert and call barring; voice tags and voice commands ([Calls](known-limitations.md#by-feature), [Speech in a call](known-limitations.md#by-feature), [Network](known-limitations.md#by-feature)) |
| Text messages | works | received, read, written, replied to, forwarded and deleted; long ones, templates, a picture message, a voice message and a business card |
| Multimedia messages | works | received and sent, one with a photo of the phone's own ([Multimedia messages](known-limitations.md#by-feature)) |
| The browser and GPRS | works | the operator's pages and pages from the web, with page conversion on and off; bookmarks and a certificate saved. The operator's settings arrive over the air. No EDGE ([Data](known-limitations.md#by-feature)) |
| Java apps | works | the built-in games and apps; apps installed over the cable; and over the air, from the operator and from a site with page conversion on and off; not from a memory card and not by infrared |
| Camera | works | photos and portrait stills, and video clips recorded and played back ([Camera on the 6230](known-limitations.md#by-feature)) |
| FM radio | works | the tuner, a station found by search, heard with a headset plugged in and on the phone's own loudspeaker ([FM radio](known-limitations.md#by-feature)) |
| Infrared | works | content installed; ngfxe's own PC dials up through the phone ([Infrared](known-limitations.md#by-feature)) |
| Bluetooth | partial | files go to *ngfxe PC* and come from it. A call rings at *ngfxe Headset*, whose button takes it and ends it, and both ends are heard. Nothing else is found ([Bluetooth](known-limitations.md#by-feature)) |
| The cable (FBUS) and PC tools | works | content installed; its contacts, messages, calendar and calls read. Over a USB cable ngfxe's own PC does the same, copies files both ways, keeps the same contacts, calendar and notes as the phone, and dials up through it. Outside the gate, gnokii and Gammu know the phone; Nokia PC Suite 5.62 does not connect ([FBUS cable](known-limitations.md#by-feature)) |
| Memory card | works | formatted by the phone, a picture moved onto it, pictures, tunes, music and video clips played from it; files deleted from it while the phone runs ([Memory card](known-limitations.md#by-feature)) |
| Phone content | works | its files read from its flash memory and its memory card, its contacts, messages, calendar and calls over the cable, all saved and exported; files put into its Gallery and onto the card, and deleted ([phone content](../guide/phone-content.md)) |
| SIM | works | the built-in test SIM, its PIN asked at power-on; fixed dialling; the card taken out and put back while the phone runs ([SIM](known-limitations.md#by-feature)) |
| Battery and charger | works | its bars follow the charge you choose; charged to "Battery full"; it warns at a low battery, switches itself off at an empty one, and charges while it is off ([Battery](known-limitations.md#by-feature)) |
| Accessories | works | a basic headset and one that names itself, a loopset, a handsfree, a car kit and a music stand, plugged in and taken out while the phone runs; the buttons of the headsets, the loopset and the music stand answer a call ([Accessories](known-limitations.md#by-feature)) |
| Snapshots | works | restored exactly in a new process, its memory card too ([Snapshots, rewind, replays](known-limitations.md#by-feature)) |
| Rewind | untested | |
| The phone's own extras | works | the voice recorder; the Music player with MP3 and AAC, from the phone's memory and from a card |

<!-- java-connections begin: Nokia 6230 -->

| Java's own connection | On the 6230 | Notes |
|---|---|---|
| `http://` | works | GET and POST, through the operator's HTTP proxy ([Java apps on the web](known-limitations.md#by-feature)) |
| `socket://` | works | |
| `datagram://` | works | not in the web app on ngfxe.com |
| `https://` | does not work in practice | today's sites refuse its old encryption, or the phone refuses their certificate ([Java's `https://`](known-limitations.md#by-feature)) |

<!-- java-connections end: Nokia 6230 -->

## Nokia 7610 (RH-51)

- Build tested: 4.0421.4, with its Euro-A languages: English, French and German. The installer's other variants, the
  Russian one among them, can be built too.
- The DSP: its own code in full (LLE), the only mode.
- What it lacks here is in [the 7610's limits](known-limitations.md#the-nokia-7610).
- Symbian OS 7.0s with S60. A new phone takes its time and date from the network
  ([date and time](../guide/running-ngfxe.md#date-and-time)).
- The screen: colour, 176 × 208 dots.
- Its keys: two selection keys, the Menu, Edit and C keys, the call keys, the five-way key and the keypad. It has no
  side keys.
- A memory card sits in its slot from the start: a blank card made here, or a card's file beside its image. With none in,
  the phone says so.
- Its Bluetooth finds the emulator's own *ngfxe PC* and *ngfxe Headset*, and no other device.
- It has no FM radio and no infrared.
- A USB cable goes into its Pop-Port, and a PC is at the other end. It does not charge the phone, as on the real one.
- After a copy of about 235 to 250 kB in its File manager, the note *Opening* can stay. The End key closes it, and the
  files are whole.
- Its skin is Nokia's press photograph of the front, in black and red.

| Feature | On the 7610 | Notes |
|---|---|---|
| Start-up, menus, keys and screen | works | switched on to the idle screen; the main menu walked from end to end and shown as a list, a theme applied; a key of each kind read by the keyboard driver |
| Lights | untested | outside the gate, the lights of the screen and the keys go out some 25 seconds after the last key and come on with the next |
| Vibra | untested | outside the gate, a call and a text make it vibrate |
| Tones and ringtones | partial | an alarm rings aloud at its time, and *Stop* ends it. Outside the gate, an incoming call rings with the tone chosen or with a contact's own, and a recorded clip can be that tone |
| Calls with voice | works | in and out on the built-in network; a call held for a minute, the far end heard throughout |
| Text messages | works | one received and opened, one written and sent, a note sent as a text |
| Multimedia messages | untested | outside the gate, received with a picture, a sound and a video, and sent with a photo just taken, on the built-in network; a delivery report comes |
| The browser and GPRS | works | the operator's home page and a page from the web, with page conversion on and off, and with direct connections on and off. The operator's settings arrive over the air; a page is saved and opened again without a connection |
| Java apps | partial | an app is installed over the USB cable. Outside the gate, apps from a card and from a web page install and start, and `http://`, `socket://` and `datagram://` answer. A connection goes straight to the site, never through the proxy of the access point chosen |
| Camera | works | the viewfinder shows the built-in test card, and a picture taken keeps it, zoomed in too; night mode makes a dark scene brighter |
| FM radio | not on this phone | |
| Infrared | not on this phone | |
| Bluetooth | partial | a business card comes from *ngfxe PC* and goes back to it, and contacts, calendar and notes synchronise with it. A call rings at *ngfxe Headset*, whose button takes it and ends it, and both ends are heard. A Java app finds *ngfxe PC*, its name and its services |
| The cable (FBUS) and PC tools | partial | FBUS is on the board's test pads alone: the phone's broadcast at its start received, its start-up reason read and its power-off answered. PC tools are untested. Over a USB cable ngfxe's own PC copies files both ways and synchronises contacts, calendar and notes, and a `.sis` and a `.jar` it hands over are installed |
| Phone content | partial | its files are listed and saved, and files are put on its memory card and deleted from it, and over its USB cable in its own memory too, outside the gate. Its contacts and messages, the SIM card's too, its calendar, to-do list and notes, and its lists of calls are read ([phone content](../guide/phone-content.md#the-7610-and-the-6600)) |
| SIM | works | the built-in test SIM: the phone registers on the built-in network with it, and a network is searched for and chosen by hand. Its directory is opened from the contacts, a text on the card is copied and deleted, and fixed dialling holds. The phone also starts with no SIM card |
| Battery and charger | works | its bars follow the charge you choose; with the charger in it charges and says "Battery full"; it warns at a low battery, switches itself off at an empty one, and charges while it is off |
| Accessories | partial | a recording and a call are heard in a headset plugged in; pulled out while a recording plays and put back in, it is heard in it again. Outside the gate, it shows its sign, and its button answers and ends a call |
| Snapshots | partial | one taken in a call, and started again in a session of its own with the call still up. The rest is seen outside the gate only |
| Rewind | partial | a reset its software did not plan is a failure the ring goes back before, and a state saved before it reaches the same one again: shown on a test program and on the phone's own software ([Snapshots, rewind, replays](known-limitations.md#by-feature)) |
| The phone's own extras | works | the alarm is set, changed, rings and is stopped; contacts, the calendar, to-do, notes, the calculator, profiles, folders and the clock's settings are used as a person uses them. The voice recorder records the microphone and plays it back |

## Nokia 6600 (NHL-10)

- Build tested: 5.53.0, on the board HWID 8414, with its Euro-A languages: English, French and German. Its image is
  built from two installers: one has the phone's software, the other these languages.
- The DSP: its own code in full (LLE), the only mode.
- What it lacks here is in [the 6600's limits](known-limitations.md#the-nokia-6600).
- Symbian OS 7.0s with S60. A new phone takes its time and date from the network
  ([date and time](../guide/running-ngfxe.md#date-and-time)).
- The screen: colour, 176 × 208 dots.
- Its keys: two selection keys, the Menu, Edit and C keys, the call keys, the joystick and the keypad.
- A memory card sits in its slot from the start: a blank card made here, or a card's file beside its image. With none in,
  the phone says so.
- Its Bluetooth finds the emulator's own *ngfxe PC* and *ngfxe Headset*, and no other device.
- It has no FM radio.
- Its skin is Nokia's press photograph of the front, in champagne.

| Feature | On the 6600 | Notes |
|---|---|---|
| Start-up, menus, keys and screen | works | switched on to the idle screen; the main menu walked from end to end and shown as a list, a theme applied |
| Lights | untested | outside the gate, the lights of the screen and the keys go out a minute after the last key and come on with the next |
| Vibra | untested | outside the gate, a call and a text make it vibrate |
| Tones and ringtones | partial | an alarm rings aloud at its time, and *Stop* ends it. Outside the gate, an incoming call rings with the tone chosen or with a contact's own, and a recorded clip can be that tone |
| Calls with voice | works | in and out on the built-in network; a call held for a minute, the far end heard throughout |
| Text messages | works | one received and opened, one written and sent, a note sent as a text |
| Multimedia messages | untested | outside the gate, received with a picture, a sound and a video, and sent with a photo just taken, on the built-in network; a delivery report comes |
| The browser and GPRS | works | the operator's home page and a page from the web, with page conversion on and off, and with direct connections on and off. The operator's settings arrive over the air; a page is saved and opened again without a connection |
| Java apps | partial | an app is installed by infrared and runs. Outside the gate, apps from a card and from a web page install and start, and `http://`, `socket://` and `datagram://` answer. A connection goes straight to the site, never through the proxy of the access point chosen |
| Camera | works | the viewfinder shows the built-in test card, and a picture taken keeps it, zoomed in too; night mode makes a dark scene brighter |
| FM radio | not on this phone | |
| Infrared | works | an app and a picture received, the app installed and started, the picture sent back; ngfxe's own PC reads and changes its files, contacts and calendar, and dials up through the phone. Outside the gate, a business card and a calendar entry received and a contact sent ([Infrared](known-limitations.md#by-feature)) |
| Bluetooth | partial | a picture comes from *ngfxe PC*, refused once and taken once, and goes back to it. A call rings at *ngfxe Headset*, whose button takes it and ends it, and both ends are heard. A Java app finds *ngfxe PC*, its name and its services |
| The cable (FBUS) and PC tools | partial | the phone's start-up reason read and its power-off answered. PC tools are untested |
| Phone content | partial | its files are listed and saved, and files are put on its memory card and deleted from it, outside the gate. Its contacts and messages, the SIM card's too, its calendar, to-do list and notes, and its lists of calls are read ([phone content](../guide/phone-content.md#the-7610-and-the-6600)) |
| SIM | works | the built-in test SIM: the phone registers on the built-in network with it, and a network is searched for and chosen by hand. A text on the card is copied and deleted, and fixed dialling holds. Outside the gate, the phone also starts with no SIM card |
| Battery and charger | works | its bars follow the charge you choose; with the charger in it charges and says "Battery full"; it warns at a low battery, switches itself off at an empty one, and charges while it is off |
| Accessories | partial | a recording and a call are heard in a headset plugged in; pulled out while a recording plays and put back in, it is heard in it again. Outside the gate, it shows its sign, and its button answers and ends a call |
| Snapshots | partial | one taken in a call, and started again in a session of its own with the call still up. The rest is seen outside the gate only |
| Rewind | partial | a reset its software did not plan is a failure the ring goes back before, and a state saved before it reaches the same one again: shown on a test program, and outside the gate on the phone's own software ([Snapshots, rewind, replays](known-limitations.md#by-feature)) |
| The phone's own extras | works | the alarm is set, changed, rings and is stopped; contacts, the calendar, to-do, notes, profiles, folders and the clock's settings are used as a person uses them. The voice recorder records the microphone and plays it back. Outside the gate, the calculator works |

## Nokia 9500 Communicator (RA-2)

- Build tested: 5.22, its telephone's software 4.55.01, for Europe in English (product code 0516733). Its image is built
  from two installers: the 9500's own and one of the Nokia 9300, which has the program that writes the phone's disk.
- The DSPs, one in each of its two processors: their own code in full (LLE), the only mode.
- What it lacks here is in [the 9500's limits](known-limitations.md#the-nokia-9500-communicator).
- Symbian OS 7.0s with Series 80. A new phone takes its time and date from the network
  ([date and time](../guide/running-ngfxe.md#date-and-time)).
- The screens: colour, 640 × 200 dots inside and 128 × 128 on the cover.
- Its keys: inside a keyboard, the four command buttons, the buttons of the programs and the five-way key; on the cover
  the call keys, the five-way key, two selection keys and the keypad. The lid opens and closes.
- Its flash image is two files with one name, the memory of its telephone and the disk of the rest.
- A memory card sits in its slot from the start, as on the 7610.
- Its Bluetooth finds the emulator's own *ngfxe PC* and *ngfxe Headset*, and no other device. Its WLAN finds no network.
- It has no FM radio.
- Its skin is made of Nokia's press pictures, closed and open, in silver. The keyboard in it is straightened to lie flat.
- On a slow device, keys react faster with the keyboard sound off: *Desk › Tools › Control panel › Telephone › Profile
  settings › General › Edit › Notifications*, then *Keyboard tone*: *Off*, *OK* and *Done*.

| Feature | On the 9500 | Notes |
|---|---|---|
| Start-up, menus, keys and screen | partial | its first start, as the factory makes it, answered key by key to the desk. Outside the gate, every program of the desk and its folders opened, with the telephone on and off; the cover's menu walked; the phone restarted by itself after a new language and after a restore |
| Lights | untested | outside the gate, the large display dims half a minute after the last key and goes black some minutes later |
| Vibra | untested | |
| Tones and ringtones | untested | outside the gate, an incoming call rings, a text arrives with its tone, and the ringing tones play |
| Calls with voice | works | one in and one out, both ends heard, the lid closed and opened during one. Outside the gate, a second call waiting and held, a call diverted, and one barred ([Speech in a call](known-limitations.md#by-feature)) |
| Text messages | works | one written and sent, one received and opened, both also during a call |
| Multimedia messages | untested | outside the gate, one with a picture received and passed on |
| The browser and GPRS | partial | the operator's settings arrive over the air, and the operator's page with a picture opens. Outside the gate, pages from the web, with page conversion on and off |
| Java apps | untested | outside the gate, installed over the USB cable, by Bluetooth, by infrared and from a card, and started |
| Camera | works | a picture and a video clip taken, found again and shown, the clip with its sound |
| FM radio | not on this phone | |
| Infrared | untested | outside the gate, cards, files and a program received, a contact and a document sent ([Infrared](known-limitations.md#by-feature)) |
| Bluetooth | untested | outside the gate, files of every kind received, a contact sent, contacts and calendar synchronised with *ngfxe PC* ([Bluetooth](known-limitations.md#by-feature)) |
| The cable (FBUS) and PC tools | untested | outside the gate, over a USB cable ngfxe's own PC copies files both ways and synchronises contacts and calendar, and a `.sis` and a `.jar` it hands over are installed. PC tools are untested |
| Memory card | partial | a text on it listed in the File manager and opened. Outside the gate, written to, and a backup made on it and restored ([Memory card](known-limitations.md#by-feature)) |
| Phone content | untested | outside the gate, its files and those on its memory card are listed, saved and exported, and files are put in and deleted. Its contacts, messages, calendar, to-do list and notes and its lists of calls are read ([phone content](../guide/phone-content.md#the-9500-and-the-7710)) |
| SIM | partial | the built-in test SIM: the phone registers on the built-in network with it. Outside the gate, the phone takes one that asks for its PIN, and starts with no SIM card |
| Battery and charger | untested | outside the gate, at a low charge it shows fewer bars. With the charger in, both displays say "Charging" and the bars run until it is out |
| Accessories | untested | outside the gate, a headset shows its sign on both displays, its button answers and ends a call with the lid closed and open, and the call is heard |
| Snapshots | partial | one taken at the desk, one while it rings and one in a call, each started again in a session of its own. Outside the gate, one restored with the lid as it was |
| Rewind | untested | |
| The phone's own extras | partial | the voice recorder records the microphone and plays it back. Outside the gate, a contact, a calendar entry, a note, a document, a sheet and slides written and there after a new start; music and films play |

## Nokia 7710 (RM-12)

- Build tested: 4.10.0, its telephone's software 2.300, for Europe (Euro 1, product code 0630809), started in English.
- The DSPs, one in each of its two processors: their own code in full (LLE), the only mode.
- What it lacks here is in [the 7710's limits](known-limitations.md#the-nokia-7710).
- Symbian OS 7.0s with Series 90. A new phone takes its time and date from the network
  ([date and time](../guide/running-ngfxe.md#date-and-time)).
- The screen: colour, 640 × 320 dots, touched with a pen: a finger or the mouse here.
- Its keys: the five-way key, Menu, Desk and Esc, two Zoom keys, the call keys, the voice key and the power key.
- Its flash image is two files with one name, the memory of its telephone and the disk of the rest.
- A memory card sits in its slot from the start, as on the 7610.
- Its Bluetooth finds the emulator's own *ngfxe PC* and *ngfxe Headset*, and no other device.
- It has no infrared.
- Its skin is Nokia's press photograph of the front, in silver.
- On a slow device, taps react faster with the phone's touch sounds off: *Desk › Profiles › General › Personalise*, then
  *Touch screen tones* and *Key tones*: *Off*, and *Done*.

| Feature | On the 7710 | Notes |
|---|---|---|
| Start-up, menus, keys and screen | partial | its first start, as the factory makes it, answered with pen and keys to the desk. Outside the gate, 28 programs opened with the telephone on and off, the keys and the pen locked and unlocked |
| Lights | untested | outside the gate, the display goes dark 30 seconds after the last key or touch |
| Vibra | untested | |
| Tones and ringtones | untested | outside the gate, an incoming call rings |
| Calls with voice | works | one in and one out, both ends heard. Outside the gate, two calls at once, one held; a call diverted, and one barred ([Speech in a call](known-limitations.md#by-feature)) |
| Text messages | works | one written and sent, one received and opened, both also during a call |
| Multimedia messages | untested | outside the gate, one with a picture received, answered and passed on |
| The browser and GPRS | partial | the operator's settings arrive over the air, and the operator's page with a picture opens, also after the phone was switched off and on. Outside the gate, pages from the web, with page conversion on and off |
| Java apps | untested | outside the gate, one installed over the USB cable, by Bluetooth and from a card, and started |
| Camera | works | a picture and a video clip taken, found again and shown, the clip with its sound |
| FM radio | works | *Visual Radio* with a headset plugged in: two stations found and heard, and muted. Outside the gate, stations saved, the volume, the radio on the loudspeaker, and in stereo with the *Stereo headset*. With the basic one it is heard in mono ([the 7710's limits](known-limitations.md#the-nokia-7710)) |
| Infrared | not on this phone | |
| Bluetooth | untested | outside the gate, files of every kind received, a contact sent, contacts and calendar synchronised with *ngfxe PC* ([Bluetooth](known-limitations.md#by-feature)) |
| The cable (FBUS) and PC tools | untested | outside the gate, over a USB cable ngfxe's own PC copies files both ways and synchronises contacts and calendar, and a `.sis` and a `.jar` it hands over are installed. PC tools are untested |
| Memory card | untested | outside the gate, music, sounds and a film played from it ([Memory card](known-limitations.md#by-feature)) |
| Phone content | untested | outside the gate, its files and those on its memory card are listed, saved and exported, and files are put in and deleted. Its contacts, messages, calendar and to-do list are read; it has no notes ([phone content](../guide/phone-content.md#the-9500-and-the-7710)) |
| SIM | partial | the built-in test SIM: the phone registers on the built-in network with it. Outside the gate, the phone takes one that asks for its PIN, and starts with no SIM card |
| Battery and charger | untested | outside the gate, at a low charge it shows fewer bars. With the charger in, it says "Charging" and the bars run until it is out |
| Accessories | partial | a headset plugged in and pulled out again, for the radio. Outside the gate, it shows its sign, its button answers and ends a call, and the call is heard |
| Snapshots | partial | one taken at the desk, one while it rings and one in a call, each started again in a session of its own |
| Rewind | untested | |
| The phone's own extras | partial | the voice recorder records the microphone and plays it back. Outside the gate, music and films play |
