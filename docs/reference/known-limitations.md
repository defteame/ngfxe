<!-- SPDX-License-Identifier: MPL-2.0 -->

# Known limitations

What ngfxe does not do yet, or does more simply than the phone. Each phone's own firmware code runs unmodified. The
shortfalls are in the hardware models and the emulated network around it.

The page goes from what a user meets to what a developer needs:

- [the phones](#the-phones) and [their features](#by-feature), the detail behind [the phones' page](phones.md);
- [the web app and the desktop app](#the-web-app-and-the-desktop-app);
- [other limits](#other-limits);
- [each hardware model's simplifications](#the-hardware-models), for developers.

## The phones

Sixteen phones are offered in both apps and on the command line: the Nokia 6220 (RH-20), 6610i (RM-37), 3220 (RH-37),
5140 (NPL-5), 7250i (NHL-4JX), 3100 (RH-19), 8310 (NHM-7), 6020 (RM-30), 1600 (RH-64), 2300 (RM-4), 1100 (RH-18), 6230
(RH-12), 7610 (RH-51), 6600 (NHL-10), 9500 (RA-2) and 7710 (RM-12).

The DSP stand-in (high-level emulation, `--dsp hle`) is offered only for the 6220's and the 6610i's builds. Every
phone's default, and the only mode of the others, runs the DSP's own code (low-level emulation, LLE).

### The Nokia 6230

The Nokia 6230 (RH-12) is on the TIKU chip, which has two DSPs.

- It needs more of your computer than the older phones, and can fall behind real time for a moment
  ([Speed](#by-feature)). In Firefox that can last for a whole call, and its sound breaks off: use Chrome, Edge or the
  desktop app for it.
- Java apps are installed over the cable and over the air alone. By infrared and from a memory card the phone takes
  none, and over Bluetooth it keeps one as a file it doesn't open.
- Its Music player plays MP3 and AAC. WAV, M4A and MP4 files are only kept, in a folder of its Gallery you choose, and
  *Install content…* says so.
- It checks every frame of an MP3 against the first. A file whose first frame is a tag frame (Info or Xing) with other
  header flags than its audio's, as ffmpeg writes it, fails that check: a short one resets the phone and a longer one
  stops after a second or so. The install says so. Files without a tag frame, or with LAME's own, play.
- Nokia PC Suite 5.62 does not connect to it over the cable. The phone refuses the program's request for a serial port,
  as a real one's would be: its firmware has no serial port to turn the cable into. As a modem your computer reaches it
  by infrared, not over the cable.
- Its flash image comes from the package's own first start, without the variant's own settings (wallpaper, bookmarks,
  download links, menu shortcuts, certificates): the phone keeps its firmware's. One text is added, `http://` as the
  home page of the tenth web connection set, which Nokia's empty web settings hold too. While all its connection sets
  are empty the phone writes them anew at every start, five seconds longer.
- Building that image takes a few minutes, as the phone's first start is run for it: about four and a half in Chrome on
  a busy computer.

### The Nokia 7610

The Nokia 7610 (RH-51) is on the WD2 chip and runs Symbian.

- It needs more of your computer than the older phones, and can fall behind real time for a moment
  ([Speed](#by-feature)).
- Over its USB cable go files, apps, contacts, calendar entries and notes, to and from ngfxe alone. The programs on your
  computer can't use the cable, nor the phone as a modem.
- If its USB cable comes out in the middle of a synchronisation, the phone's own program for it can end (*App. closed,
  Srcs*): switch the phone off and on. The next synchronisation puts nothing there twice. If many new contacts were on
  their way, it can list some as "Not certain whether these are on the phone". Look on the phone: if they are missing,
  press *Send anyway* and synchronise again.
- If you cancel a synchronisation over Bluetooth soon after it began, the phone can refuse the next one. Try once more:
  everything arrives, and nothing is doubled.
- Its software takes notice of a USB cable only as it goes in. One that is in while the phone starts is found once it is
  taken out and put in again. While it asks for the time and the date, it takes no notice of any: a file sent meanwhile
  waits until you have answered both.
- Bluetooth sometimes stays Off when you switch it on. Choose On again.
- If Bluetooth is off when you send something and you let the phone switch it on, the phone can go back without sending.
  Send it again.
- *Phone content* changes the files in its own memory only while it runs, over its USB cable. While it is off, files go
  onto its memory card alone. It lists contacts without their birthdays.
- Its browser can close by itself on some web pages as their sites send them, short ones too, and usually does so again
  when the page is loaded again. A new 7610 in the apps starts with *Convert pages to be viewable on the phone* on
  (*Configuration*, *Network*), and no converted page was seen to close it.
- Its flash image comes from the package's own first start, which takes a few minutes to run. ngfxe makes what the
  package lacks: its radio's receive tuning, and the start-up reason the phone reads for that start (a stand-in), on
  which it formats its C: drive itself. ngfxe also answers the questions of that start. Nokia's product profile is left
  out.

### The Nokia 6600

The Nokia 6600 (NHL-10) is on the 7610's chip and runs Symbian too.

- It needs more of your computer than the older phones, and can fall behind real time for a moment
  ([Speed](#by-feature)).
- A Symbian app sent to it is best opened from *Messaging › Inbox*. On a phone whose Inbox was empty, *Show* at "1 new
  message" can leave its installer standing at "Installation". *Cancel* ends it, and the app stays in the Inbox. Whether
  a real 6600 does this too is not known.
- PC Suite does not reach it over infrared or Bluetooth.
- After a restart its *Phone and SIM* settings say *Off* for fixed dialling that is on. The page behind that line says
  *Fixed dial active*, and a number off the list is not called. This comes from the phone's own software: the card
  answers it as it answers the 7610, which says *On*.
- Send apps to it over Bluetooth ([installing content](../guide/running-ngfxe.md#installing-content)). An app installed
  from the memory card can show a number and a stand-in picture in the menu until the phone is restarted. That comes
  from ngfxe's timing: the phone's memory takes no time here. An install from the card can also break off without a
  message, and the app is then not in the menu. That is a fault in the phone's own software; a real 6600 should do it
  too, but it is not proven on one.
- *Phone content* puts files on its memory card and deletes them there, not in the phone's own memory. It lists contacts
  without their birthdays.
- Its own browser is slow with long pages. A 120 KB web page, as its site sends it, takes the phone about two minutes to
  lay out after it has loaded. If the screen saver comes on in that time, a minute after the last key, the browser
  closes some 20 seconds later. A key pressed now and then keeps it open. A new 6600 in the apps starts with *Convert
  pages to be viewable on the phone* on (*Configuration*, *Network*): pages come shortened and appear within seconds.
- Only software 5.53.0 on the board HWID 8414 is tried, the global software with its European variant (English, French
  and German). Its image is built from two installers, one with the software and one with the variant.
- Its image comes from the package's own first start, as the 7610's does, with the same things made and left out, and
  takes a few minutes too.

### The Nokia 9500 Communicator

The Nokia 9500 (RA-2) has two processors: a cellular one, as in ngfxe's other phones, and an application processor that
runs Symbian. Its flash image is two files with one name, the memory of the first (`final.nor`) and the disk of the
second (`final.nand`). From the first alone the application processor stays off, and the phone does not start.

It needs more of your computer than the older phones, and can fall behind real time, most of all in the first two minutes
after it is switched on ([Speed](#by-feature)).

In the apps it starts with its lid closed, and ngfxe switches its telephone on by holding the power key for three
seconds. The outer display is dark for about 50 seconds, then it shows the network's name, the time, calls and new
messages, and you can dial there. Open the lid for the desk on the inner display. The phone answers its power key only
with the lid closed, so the apps close it for the key where you switch the telephone on with the lid open, and open it
again. From second 18 to 45 of a start it does not notice the key at all: switched on then, the telephone is on, and the
lid open again, before the start's first minute is over. The command line starts the phone open, with its telephone off:
close the lid and hold the power key for three seconds. The key held as long again switches the telephone off.

Sounds, music, films and ringing tones play through its loudspeaker, and *Voice recorder* records from the microphone.
How loud they are has not been compared with a real phone.

Its camera takes photos and records video clips, and RealPlayer plays them. While it records one, the phone runs
clearly slower than a real one. A film plays only a little slower.

Its flash image is made from Nokia's packages alone. ngfxe makes its radio's receive tuning, which they lack, writes its
product profile as in Nokia's file but for the keyboard, and answers the questions of its first start.

Its keyboard is the one in Nokia's press pictures, number 10 of those its software knows. Nokia's product code for this
software, 0516733, goes with the British keyboard, which has some signs on other keys.

Your [computer's keyboard](../guide/keyboard.md) types on it, but for this:

- An accent key types nothing, and the letter after it comes without the accent. On some layouts `^` and `~` are accent
  keys too. Tap the phone's Chr key, the right Alt, and choose the letter or the sign from the list that opens.
- In a browser's tab Ctrl+N, Ctrl+T and Ctrl+W are the browser's. The phone gets them in a full screen and in the
  desktop app.
- A Ukrainian or a Russian layout has no key of its own for `@` and some other signs: change to a Latin layout, or use
  the drawn keyboard.
- On a Mac no key switches Bluetooth and infrared: use the drawn keyboard. The keys were not tried on a Mac's own
  keyboard yet.

Web pages as their sites send them take long over GPRS: a long article shows its text after more than a minute, and
pictures that a site gives only over `https://` stay empty boxes. With *Convert pages to be viewable on the phone* on
(*Configuration*, *Network*), such a page stands after about 15 seconds, its pictures with it. A new 9500 in the apps
starts with it on.

What is missing:

- Bluetooth: a headset's voice.
- WLAN: a search finds no network, so there is none to connect to.
- Taking the memory card out while the phone runs. Another card restarts it, with its lid and its telephone as they were.

Web asks for an access point at first, and its list is empty until you have opened and saved the operator's settings
message. Programs show an empty window for some seconds while they open. How long a real 9500 takes has not been
compared.

With the operator's network off, a new one asks for the time and the date. So does any that was off for 63 days or
longer: its own software takes no clock that has counted so many days. It then shows 09:00 and 1 January 2005, so set
both. A run of `ngfxe run` without `--rtc` asks the same.

If you open the lid of a new 9500 within about a minute of its first start, the desk's title says *Saturday 1st January
2005* beside the right time: the phone writes it before the network has told it the date. Open any program, and the date
is right when you come back.

### The Nokia 7710

The Nokia 7710 (RM-12) has two processors too, and Symbian with a touch screen in place of keys. Its flash image is two
files as well.

- It needs more of your computer than the older phones, and can fall behind real time, most of all in the first two
  minutes after it is switched on ([Speed](#by-feature)).
- Without a memory card it takes about 14 seconds longer to start. Nothing in the phone tells its software whether a
  card is in the slot, so it asks hundreds of times and waits for an answer each time. Whether a real 7710 starts as
  slowly without a card is not known.
- With the operator's network off, a new one says "Date and time incorrect. Update settings?": *Update* opens the page
  where both are set.
- Sounds, music and films play through its loudspeaker, and *Voice recorder* records from the microphone. How loud they
  are has not been compared with a real phone.
- A song can stop for a moment in its first seconds. A call or a message that arrives while it plays can interrupt it
  for a second or two. On a new 7710 the operator's settings arrive once, a few minutes after the first start, and a
  song that plays then can break up for up to half a minute. A call in that time can ring about ten seconds late, and
  *Send* pressed before it rings opens *Recent calls*.
- Its camera takes photos and records video clips, and RealPlayer plays them. While it records one, and while it plays
  a film, the phone runs clearly slower than a real one.
- Web pages as their sites send them take long over GPRS: a long article shows its text after about two minutes. With
  *Convert pages to be viewable on the phone* on (*Configuration*, *Network*), it stands after about 15 seconds. A new
  7710 in the apps starts with it on.
- Its browser closes by itself on some web pages as their sites send them, and does so again when the page is loaded
  again. No converted page was seen to close it.
- With no memory card in, it can stay at the NOKIA logo when it is switched off and on again on the phone: in 7 of 48
  tries it did. With a card in, as a new one in the apps has, it did in none of 48. Stop it in ngfxe and start it
  again, and it comes to its desk.
- Very rarely, with a card in too, it stays at the NOKIA logo as it starts, even after its desk has shown for some
  seconds. If the logo is still there after three minutes, stop it in ngfxe and start it again, and it comes to its
  desk.
- Switched on with its battery almost empty and the charger in, it shows the NOKIA logo on and off for four to five
  minutes, then a charging battery. Hold the power key then, and it comes to its desk. Whether the logo of a real 7710
  comes and goes like this is not known.
- After it is switched off, wait about five seconds after its display goes dark, then hold the power key once. An
  earlier press is not taken.
- The first text after it starts: wait about five seconds after its note appears, then tap *Open*. Its Messaging is
  still starting then, and after an earlier tap nothing opens, or *Close* leaves an empty window, after later texts
  too. The Desk key leads out, and the texts are in the Inbox.
- An alarm switches its radio off. Tap the radio's button to go on.
- No memory read from a 7710 is known. Its two images are made from Nokia's package alone, and the values a factory
  tunes on each phone (its radio's levels) are made, not measured. ngfxe also answers the questions of its first start,
  the touch screen's calibration among them.

What is missing:

- The pictures and texts some stations sent to *Visual Radio* over the network.
- Bluetooth: a headset's voice.
- Stereo with the basic headset, Nokia's mono one: the phone plays the same on both its sides. With the *Stereo headset*
  music and the radio are in stereo.

### The Nokia 8310

- Its ringing tones, message tones and game sounds play as a small buzzer sounds. How it sounds is an estimate from the
  data sheets of similar buzzers, not measured on a real 8310.
- Its screen changes at once. On the phone the old picture takes a moment to fade.
- Its screen's colours are read by eye off photos of real phones, not measured. They do not change with the angle you
  look from, as the real ones do.
- A call takes more of your computer than on the other phones: in a browser its first seconds may run slower than real
  time.
- The third start of a new 8310 takes longer than the others, by one to about seven seconds, depending on your computer.
  The phone tidies its own memory then: it copies what it keeps to a free part and clears the old one. The starts after
  it are quick again.
- Calling by voice does not find the names on the SIM card on an 8310 made before 0.4.7: the phone keeps no voice tag
  for them. Names in the phone's own memory are found. A new 8310 finds both.
- Its radio chip's receive delay is fitted to its cell search, not measured ([the table](#the-table)). Samples still in
  that delay when a receive window closes are dropped. Whether the phone itself passes them on is not known.

### The Nokia 3100

Its radio chip's receive delay is fitted to its cell search, not measured ([the table](#the-table)). Samples still in
that delay when a receive window closes are dropped. Whether the phone itself passes them on is not known.

### The Nokia 1600

- A PC program that asks for its contacts over the cable can restart it when one has a long name or number: from eight
  letters on, its software's answer has no room for the name. The apps read its contacts from its memory instead.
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

### The Nokia 1100

- Its ringing tones, message tones and game sounds play as a small buzzer sounds. How it sounds is the 8310's
  estimate, from the data sheets of similar buzzers, not measured on a real 1100.
- No flash memory read from an 1100 is known. Its image is laid without the values a factory tunes on each phone (its
  radio's levels, its battery's readings), and it registers and takes calls without them.
- Its radio chip's receive delay and transmit lead are those fitted on the 3100, not measured on an 1100
  ([the table](#the-table)).
- Its screen's lit colours are taken from Nokia's pictures of the phone, not measured on a real one with its light on.
  Its screen changes at once, where the phone's old picture takes a moment to fade.
- gnokii asks for the phone's IMEI and its version together, and the 1100's link then stalls, as the 2300's does. Asked
  one at a time, both are answered.

## By feature

| Feature | What is missing or simplified | Phones |
|---|---|---|
| Speed | At its start, as a call begins to ring and as it is answered, a phone can fall behind real time for a moment, and its sound can break off. In the browser, on a computer that runs a phone slower than real time, its ring can begin up to three seconds late. The 9500 and the 7710 need the most of your computer, then the 6230, the 7610 and the 6600. For about two minutes after they are switched on, the 9500 and the 7710 are busy with their own start, and a ring or a song played in that time can break up. In the desktop app the 9500's ring can have short breaks later too. On Windows a phone in a browser window that is out of sight can run slower, and its ring can break up. On a fast computer a call runs at full speed a few seconds after you answer. The 6230, the 7610 and the 6600 use a second processor core in the desktop app, in Chrome, in Edge and in Firefox on a computer with at least 4 logical processors (Windows shows the number in Task Manager). In a browser on Android and in Safari on a Mac, of these three only the 6230 does. In every browser on an iPhone or iPad they use one. For the 9500 and the 7710 the desktop app uses a second processor core in calls on a computer with at least 6 logical processors. Chrome, Edge and Firefox use one in calls from 8. Safari on a Mac does so only some of the time. In other browsers they use one. With one core they fall further behind at these moments. In Firefox the 6230 can fall behind for a whole call, even with two. Heavy programs for the 7610 and the 6600, such as film players of other makers, run slower than real time. On an Android phone every phone here is slow with the DSP's own code: a 6220 runs at a third to two thirds of real time there, and the five named here run slower still. | all; the 9500, 7710, 6230, 7610 and 6600 most |
| Several phones in one Safari tab | In Safari, a phone can run very slowly for a while after several phones have run in the same tab. Open ngfxe in a new tab to avoid it. | all |
| Memory in Firefox | The page takes about 0.5 GB with an older phone, and 1 to 2 GB with the 6230, the 7610 or the 6600, of which their second processor core takes 200 to 400 MB. With the 9500 or the 7710 it takes about 1.5 GB in WebKit, Safari's engine, which is near what an iPhone gives a page. Where the browser closes the page for that, the phone starts again by itself once the page is back. It grows while a phone runs: with an idle 3100 by 199 MB an hour in Firefox 155 on Windows 11 and by 141 in Firefox 162 on Linux, with an idle 6230 by 114 and 84. Reload the page to free it: the phone starts again and keeps its files. | all |
| Calls | Speech calls only: a data call (CSD, HSCSD) or a fax is refused at once. One at a time, unless the network offers its services: then call waiting, hold, two calls at once, a conference of two callers, call divert, a voice mailbox at 5550103 where a diverted caller leaves a tune, call barring (password 0000), service codes such as `*100#` and delivery reports for text messages. The apps offer them on every phone, the command line with `--net services=on`. A third caller hears the busy tone. A call for a closed user group is refused, as the SIM is in none. The network tells a phone no call charges. The far end is ngfxe's: by the number dialled, an echo test, music on hold or a tune. | all |
| Speech in a call | With the DSP's own code, both ways through the phone's codec (full rate; EFR and AMR as options; the 6610i, the 3100 and the 8310 have no AMR); the far end sends frames for full rate, EFR and AMR 12.2 only, so AMR's other modes are silent. The streams' additional AMR modes (10.2, 7.95 and 4.75) are available only for the test patterns. With the stand-in there is no speech codec: ngfxe plays the far end's sound to the earpiece itself, and the microphone is heard only as the echo test's echo. | all; the stand-in on the 6220 and 6610i |
| Echo test | You hear only parts of a long sentence: the phone turns its own microphone down while sound comes in, and here your own words come in while you still speak. | 6220, 6230, 7610, 7710, 9500; the others not measured |
| Volume | Each sound plays at the level the phone sets for it: the ringing volume, the keypad tones' level, the call's volume. How loud the loudspeaker is against the earpiece is in no document read: each sound at its default plays as the phone's DSP makes it, and on the 6230, the 7610 and the 6600 the earpiece is set 6 dB below the other outputs. Through a headset, a car kit or a loopset a sound plays by its code against the phone's own references. With the stand-in, a change of volume is heard from the mixer's next 10 ms, not from the phone's write. | all |
| Plus by the computer's keyboard | A phone has no plus key of its own: ngfxe presses its star key twice, which writes a plus in a number. In the text of a message the phone opens its list of signs instead. | those with number keys |
| Text messages | The network sends a phone plain text of up to 6 messages (918 characters, 402 where a character is outside the GSM alphabet). The 3100, 3220, 5140 and 6020 show it as one message (the 6020 joins all 6, the most ngfxe's network sends), the 6220 joins 4 messages, the 6610i and 7250i 3, and the 8310, 2300, 1600 and 1100 show each message on its own. Business cards, ringtones, logos and other special texts go only to the phones that take them; only the 8310 takes a caller group's logo. The 7610 and the 6600 save an operator logo but don't show it here: ngfxe's network has the number 001 01, and the 7610 looks for the logo under the number without its leading zeros. The 1100, 1600 and 2300 save one too, and their idle screen goes on showing the network's name. None goes over GPRS: a phone set to that sends them the usual way. A text sent with `--port-in` to a port that no program waits on stands in the 7610's and the 6600's Inbox like any other; the 6230 refuses it and shows nothing, and the log says so. | all |
| Messages on their way | A message the phone hasn't received yet waits on ngfxe's network, also while the phone is switched off. So does a text the phone has no room for, until you delete a message in the phone. What waits is lost when you stop the phone in ngfxe, or close the page or the app, also when it was sent only two or three seconds before: send it again. Switched off just as a text message arrives, a 3100 with firmware 06.31 can come back on and a 6220 with firmware 06.34 can stop with *Run ended*. The text is kept. | all |
| Position requests | The network tells the phone who asks where it is, and hears whether its user allows it. No position is measured, and none is given to whoever asks. The 3220, 5140, 6020, 6230, 7610 and the 6220 with 04.08 ask their user. The 1100, 1600, 2300, 3100, 6600, 6610i, 7250i, 8310 and the 6220 with 06.34 tell the network that their software takes no such requests, so the window doesn't offer them there. | all |
| Voice recorder | Records silence with the stand-in. | 6220 (the stand-in's one phone with a recorder) |
| Data | GPRS with coding schemes CS-1 to CS-4 (`--net cs=`), on one timeslot unless `--net slots=` gives the cell more. A download starts on one, runs on as many as the phone's class allows while more than about two seconds' worth waits for the phone (5,500 octets in CS-4), and goes back to one when nothing has waited for half a second, or at once when a file (more than 30,000 octets on one connection) is all there; what the phone sends stays on one. With the stand-in, one packet-data timeslot. No EDGE (EGPRS). | 6220, 3220, 5140, 6230, 6020 have EDGE on the hardware |
| Calls and texts during data | While receiving data and for about 4 s afterwards, the phone is on the packet channel and misses pages on the common channel. A call to it fails. A text arrives within half a minute or when the phone next uses the network. | Phones using packet data |
| Data connections | A key press can cost the phone its network for about 20 s, if the key's tone starts at one moment of a radio frame. The phone finds the network again by itself. Until then a new data connection fails ("Connection not available"), a call rings up to about 15 s late, and a text comes about half a minute later. It is rare: none of 2,424 key presses on the idle phone, 7 of 1,201 at one place in its menus, 1 of 24 just after a download. None was seen on the idle 3220 and 6020 (1,200 key presses on each build), or just after a download on the 6220, 6610i, 3220 and 7250i (64 moments). The Silent profile, which turns keypad tones off, avoids it. | 5140 |
| Web pages after a call | With the stand-in no web page opens once there has been a call, made or received: the phone says "Connection not available". With the DSP's own code, the default, they open. The 6610i isn't checked. | 6220 |
| Multimedia messages | With the stand-in the 6220 06.34 receives the notification of an echoed message but refuses the message about five minutes later. The 6610i 04.40 can leave an incoming message unfetched. Use the DSP's own code to fetch these messages. The 6230 names a message it receives by its clock and the sender, and until its time and date are set the clock begins again at each start: a message that comes as many seconds after the start as an unread one from the same number did is lost, and a later one isn't fetched in that session either. Set its time and date once. | 6220 06.34, 6610i 04.40, 6230 |
| Reports of a multimedia message | A delivery report always says that the message was delivered, as the operator in ngfxe takes every message. A message to an e-mail address gets none, and one to more than eight numbers gets eight at most. | all with multimedia messages |
| Programs of the 9500 and the 7710 for the network | They have programs for e-mail and for synchronisation over the network, but the operator has no mailbox and no Sync service for these two phones yet, and sends them the settings for the web and multimedia messages alone. Their contacts and calendar are synchronised over the USB cable or Bluetooth. | 9500, 7710 |
| E-mail | The phones' e-mail programs use a mailbox inside ngfxe that reaches nobody else; there are no accounts at mail providers. The programs' secure connection doesn't work: it is older than any server of today accepts. | 7610, 6600, 6230, 6220, 5140, 3220, 6020 |
| E-mail with files | Their E-mail, Nokia's own Java program, shows and sends text only, without attachments. | 6230, 6220, 5140, 3220, 6020 |
| E-mail's first opening | The certificate the program is signed with ended in January 2016: with a later date its first opening says "Invalid file" (6230, 6020 03.52) or "Invalid application" (3220, 6020 05.22). Set the phone's date to 2015, open E-mail once, then set the date back. The 6230's then says its settings are incomplete, although they are saved: switch the phone off and on, then open it again. The real phones most likely do the same (not tried). | 6230, 3220, 6020 |
| E-mail's settings on the 6220 | It takes none from the operator: its mailbox is typed in on the phone. The app shows what to type. | 6220 |
| Synchronisation | The phones' Sync programs use a service inside ngfxe that reaches nobody else: it keeps contacts, calendar entries and to-dos, and notes where the phone synchronises them. Of a synchronisation that broke off, *Synchronisation…* names the entries that may be on the phone, and sends them again when asked to; it also names what the phone did not take. A phone switched off in the middle of one (any but the 7610 and the 6600) forgets which of its contacts were new, changed or deleted, and no longer takes a change to one it had: ngfxe gets a new or changed one once it is changed on the phone again, and keeps one deleted there without sending it back by itself. Entries that the phone has already are there twice if their file is added after a synchronisation, not if it is added before. The window keeps its entries when the phone is switched off and on, and snapshots keep them; any other restart (*Restart now*, *Start again*, or *Stop…* and a new start) empties it until the next synchronisation brings the phone's entries back (perhaps only a few contacts of a phone that was switched off in the middle of one). A 6610i or a 7250i may stop with *Run ended* when it is switched off in the middle of one: *Start from before the failure* keeps the entries. Of the 6220, only software 6.34 synchronises here: with 4.08, a phone switched off in the middle of one may not synchronise its contacts again until they are all deleted, and other versions are treated the same. | 7610, 6600, 6230, 6220, 6610i, 7250i, 5140, 3220, 6020 |
| Date and time | The network sends its time as the phone registers, and again after the phone stood still for a minute or more or went on from a snapshot. It then waits for the phone's next call or text, or until the phone has been left alone for half a minute, its display's light out, and the phone shows the old time until then. One whose light never goes out waits for its next call or text. The phones set their clock to the full minute: told in a call or a text, they can be up to a minute off. A change of the computer's time zone while the phone runs reaches it only then. A 6230, 7610 or 6600 kept from an earlier version has its own setting for it Off: switch it on in the phone's menu. A 7610 or 6600 that is closed or switched off within about a minute and a half of its start can ask for the time and date once more at its next start. | all |
| The Menu key and the screen saver | While the screen saver is on, about one press of the Menu key in twenty only ends it: the menu shows for a moment and the idle screen comes back. Press Menu again. Whether a real phone does this too is not known. | 7610, 6600 |
| Network | One emulated cell and operator: no handover, frequency hopping or ciphering, no neighbour cells. The stand-in reaches the network message by message, not in radio bursts, with no measurement reports. With it, a call you make in the first four seconds after a text message arrives can end with "Error in connection": call again. With the internet on, the operator sends its settings to a new phone once, 15 seconds after its first registration (a 9500 gets them after 60, a 7710 after 120), and later only when asked. They are its settings for the internet, multimedia messages, e-mail and synchronisation. Others, such as the voice mailbox's number, it doesn't send. | all |
| A 6610i built without a product file | At its first start alone it finds the network only after about a minute; at every later start it takes a few seconds. | 6610i (measured with 04.40) |
| Java apps on the web | A Java app that asks only for pictures over HTTP gets them as the browser would, fitted to the screen, when page conversion is on. | 6220, 3220, 5140 |
| The browser's `https://` | With *Allow direct connections* on (`--net relay=on`) the phone makes its own secure connection, which ngfxe carries as it is, to port 443 only. Most of today's sites refuse the old encryption of these phones, and an address typed with `http://` goes through the operator, which fetches the secure version itself. Links in a page the operator converts go that way too; a page made for phones is passed on unchanged and keeps its `https://` links. Of a site whose certificate the phone can't check, it asks first. The operator's own pages open with `http://` only. | 6220, 3220, 5140, 6230, 6020, 7610, 6600 |
| A secure page with plain pictures | The phone asks *Some items are unsecure. Load unsecure items?* Answered with *No* only after the last picture has arrived, the phone restarts: a fault in its own browser. *Yes*, or *No* while they are still arriving, works. | 5140, 6220 06.34 |
| Java's `https://` | Does not work in practice on the 3220, 5140, 6230 and 6020: most of today's sites refuse the old encryption of the app's own secure connection, and these phones take only a certificate whose issuer they know, so the app gets an error. The 7610 and 6600 ask about such a certificate, and a site that still accepts the old encryption works. The 6220, 6610i, 7250i and 3100 offer Java no `https://`. | 3220, 5140, 6230, 6020, 7610, 6600 |
| SIM | A built-in test SIM only: fixed authentication, no SIM Toolkit (a menu of the card's own), no security module (for signing on web pages), one line, no list of service numbers; a PIN or none. Its phone book has 10 names, on the 6230 100. `ngfxe run`'s card takes any code where a phone changes one, unless `--sim full` asks for the card the apps use. It answers at once, where a real card takes some time over a command. Some of its control bits are stored, not acted on. | all |
| IMEI | Not emulated: `*#06#` shows question marks. | all; the 9500 and the 7710 not checked |
| Warranty screen | Not emulated: its fields are empty. `*#92702689#` shows zeros and no purchase date; `*#7760#` shows no production serial number, or 0. | all; `*#7760#` all but the 8310; the 9500 and the 7710 not checked |
| Camera | Stills come from ngfxe's own JPEG encoder; the camera accelerator is emulated at its interface. How much night mode brightens a dark scene is chosen. | 6220, 6610i, 3220, 5140, 7250i, 6020 |
| Camera on the 6230 | The phone encodes JPEGs and video clips itself. Its pictures can differ slightly from real ones because the precise arithmetic of TI's image and video extensions is unknown. | 6230 |
| FM radio | Five emulated stations playing built-in sounds. Two of them are heard in stereo on the 6230, 6220, 6610i, 7250i, 5140 and 7710 with a headset that tells the phone its name; all else is in mono. A headset must be plugged in, as on the phone. | 6220, 6610i, 5140, 7250i, 8310, 6230, 2300, 7710 |
| Pop-Port camera and radio | The Nokia Fun Camera and the FM radio headset, the 3100's camera and radio, plug into its Pop-Port and are not emulated. | 3100 |
| Transmit windows | Each window's last 45 samples (60 for an access burst) are the empty FIFO's: the model sends 0 there. What a real MFI sends there, and how the radio chip's lead splits between transmit and receive latency, is not known. | 3100 |
| Infrared | Slow infrared (SIR) only. PC tools reach it through `ngfxe irda gateway` ([how](../guide/running-ngfxe.md#infrared)). | 6220, 6610i, 5140, 7250i, 8310, 6230, 6020, 6600, 9500 |
| Contacts, calls and messages over the cable | A PC, and the apps' *Phone content*, get the phone's own contacts alone. The firmware refuses a PC the contacts on the SIM card, to read and to write, and the calls, of which it says only how many there are, and gives it neither messages nor calendar. What is on the SIM card is kept. | 1600, 2300, 1100 |
| FBUS cable | The UART sets no error bits and does not detect a PC's rate: both ends always run at the phone's. | all |
| A request the firmware cannot take | Some requests of old PC tools make the firmware reset the phone, gnokii's `--getprofile` among them. The apps start the phone again from its memory and say so; `ngfxe run` ends. | 6220, 6610i, 3220, 5140, 7250i, 3100, 6020 |
| Codes that restart the phone | `*#7220#` and `*#7230#`, and on the 3100's 03.10 OK to a speech codec code, make the firmware reset the phone. The apps start it again from its memory and say so; `ngfxe run` ends. | 6610i, 7250i, 3100 |
| Gammu's identify on the 2300 | Now and then it restarts the phone. Its SIM-lock request makes the firmware read the lock data, which ngfxe does not hold, and on that empty read the firmware frees a pointer it never set. The 3100, 3220 and 6610i take the same path, harmlessly in every run so far. | 2300 |
| Asserts and resets | On the 3220's 06.22 and the 6020's 05.22 ngfxe finds the assert handler by its shape and its own message alone: no run there has hit an assert yet, so that one stops a run, restarts the phone in the apps and is rewound to is inferred, not seen. An unplanned reset is caught. On the 8310 an assert is caught at the reset it ends in; one after which its software goes on is not reported. | 3220, 6020, 8310 |
| Accessories | The TTY adapter (HDA-10) is not offered: its identity is not known. The 7610, the 6600 and the 9500 take the basic headset alone, the 7710 that one and the stereo headset. As on the real ones, you say on the phone what is in: a headset, a loopset or a text phone. | all but the 8310 |
| Functional covers | The 3220's Fun Shell: its presence, its link and the Java suite it installs; not its own software, its LEDs (the app draws them) or its motion sensor. The 5140's GPS shell: its link only, no GPS answers. | 3220, 5140 |
| Push-to-talk | The operator's service inside the emulated network, with its test peers; two emulated phones in one group only from the command line (`--poc-link`). | 5140, 6020 |
| Streaming | The operator's own server and its one clip, the project's test patterns, linked on the operator's home page ([streaming](../../src/emulator/libs/network/ngfxe-ipnet/README.md#streaming)); no stream from the internet. Audio alone: the 6230 refuses a stream that has video beside its audio, and no video is offered. The clip's AMR mode is the one the cell's packet channel carries in real time, 4.75 kbit/s at the default CS-1 up to 12.2 at CS-4. | 6230, 7610, 6600 |
| Battery | The ADC converts at once. With the stand-in, the burst-timed battery sample and its interrupt never come. | all; the sample: 6220, 6610i |
| Bluetooth | The phones find the emulator's own *ngfxe PC* and, once it is switched on, *ngfxe Headset*, and no other device: no car kit, no car phone that uses the phone's SIM card, and no other accessory. Two emulated phones do not find each other. Your computer's own Bluetooth is not used, so PC tools can't reach a phone by it, nor use one as a modem. On the 9500 and the 7710 a headset carries no voice. | 6230, 7610, 6600, 9500, 7710 |
| Memory card | The card lies under the battery, as on the real phones, so a running phone is switched off and on again when you change it. So it is when you add files to the card of a 6230 or a 6600, and when you delete some from a 6600's. The 6230 installs no Java app from a card: its Gallery says "File format not supported". Another card restarts the 9500 and the 7710 too. | 6230, 7610, 6600, 9500, 7710 |
| Chat and presence | The phones have menus for them, but no service answers. | all with these menus |
| Programs with nothing to connect to | *Device manager* and *Lifeblog* on the 7610 open but have no service here. | 7610 |
| A memory card's size on disk | Each of the three sessions a phone keeps for its replays, and an older one a snapshot needs, keeps the card as it started, compressed: a card full of photos and music compresses little, so it makes the phone's folder larger by up to three times its size, and once more for each such snapshot. | 6230, 7610, 6600, 9500, 7710 |
| Replay logs from 0.4.3 and earlier | A log those versions recorded from power-on plays back with the chip id ngfxe now gives these phones (it was the pair's other), so after the firmware reads the id it may end elsewhere than its session did: a log names no version or chip id to tell it by. A log that starts from a snapshot plays back as recorded. | 6220, 3220, 5140 |
| Snapshots, rewind, replays | A snapshot restores only in the DSP mode it was taken in. In LLE mode it usually can't be continued in another version of ngfxe: the apps then offer to make a new phone from the memory in it. That phone gets the SIM card as the kept phone has it now, not as it was on the day of the snapshot: the 8310 and the 3220 keep text messages on it. The kept phone starts as usual. Snapshots of the 6220 and the 6610i that 0.4.6 took in HLE mode go on in 0.4.7, with *Start from it* or *Restore*. *Load the last snapshot* and *Load snapshot file…* usually can't load a snapshot from an earlier run into the running phone. The apps then ask whether to restart the phone from it, as *Restore* in *Snapshots* does. The desktop app asks only about snapshots in the phone's own folder. The apps keep a rewind ring (`--rewind 100M:4`) whose capture is offered only after a failure: there is no stepping back on demand. The apps record each session's replay log, and only `ngfxe run --replay` plays one back. A phone keeps the last three replays and the compressed starting image of each. It retains an older replay while a snapshot depends on it. After deletion of the snapshot the next start can discard that replay. | all |

## The web app and the desktop app

Both run the same core, so a phone behaves the same in each. What differs is what each can reach on your computer.

| Feature | Web app | Desktop app |
|---|---|---|
| Platform | a browser | Windows only |
| Real web pages in the phone's browser | through the site's gateway (`ngfxe-gateway`), where the site has one: on the hosted site, to public addresses on ports 80, 443 and 8080; off without one | your computer's own connection |
| Java's own connections (`socket://`, `datagram://`) | the gateway's relay, where the site switches it on: on ngfxe.com, TCP to ports 80, 110, 143, 443, 993, 995 and 8080 and no UDP; a gateway you run yourself can also allow chosen UDP ports ([the relay](../../src/hosting/apps/ngfxe-gateway/README.md#the-relay)) | TCP and UDP to the public internet, any port but TCP's 25 |
| PC tools over the FBUS cable or infrared | through `ngfxe bridge` on your computer, once the browser has asked you ([how](../guide/running-ngfxe.md#bridge)); not in Safari on an `https` site | the app listens on TCP itself |
| Camera and microphone | the browser's, as it allows; for the 9500 and the 7710 not tried in Safari yet | the computer's, which the app asks once per phone |
| The DSP stand-in | a second module: switching restarts the core, the phone stopped | one core runs both |
| The DSP's own code | translated to WebAssembly; a call's first seconds are slower on a page that is not cross-origin isolated | translated to native code |
| The other side in a call | with *Sound buffer* on, as it is at first, heard 0.3 s late; where the computer falls behind, later, up to a second, with waits at pauses in the speech; a key you press drops what was still to be heard of it | the same, but *Sound buffer* is off at first |
| Short stops in the sound | with *Sound buffer* on, as it is at first, the FM radio can stop for a second or two in a soft passage when the computer fell behind shortly before; a recording you play can stop once, for about a second and a half, shortly after it begins | the same, but *Sound buffer* is off at first |
| Snapshots | kept in the browser's storage, each also downloaded | files |
| The 6230, the 7610, the 6600, the 9500 and the 7710 | modules of their own, one for the 6230, one for the 7610 and the 6600 and one for the other two, downloaded on a page that holds or makes one | in the same program |

The command line (`ngfxe run`) differs from both:

- It has more DSP choices: `null`, `shadow` and `replay:FILE`.
- It plays replay logs back, and links two push-to-talk phones.
- It plays no sound. `--audio-out` writes a WAV file.
- Its camera and microphone are a file, a test pattern, the built-in phrase or none.

## Other limits

- The network is emulated: one virtual cell with just enough of an operator to register, page, call, text, carry
  multimedia messages and GPRS. Real sites are reached only when asked (`--net internet=host`, or the apps' internet
  setting).
- Web app: if a phone runs in another tab and can't be saved there, *Export phone instance…* in this tab gives the phone
  as it was last saved, and the page doesn't say so.
- No firmware is included in the repository. You provide your own
  ([the firmware you bring](../guide/running-ngfxe.md#the-firmware-you-bring)).
- No phone's speed is measured as a whole. Timings come from data sheets, the firmware's own behaviour and, for the
  6230's memory, a benchmark's published results. Single values were measured on real phones: the times of a 9500's
  memory, caches and flash disk, and what its Bluetooth chip says of itself; what a 7610's processor says of itself, and
  how its memory is laid out; the form of a 5140's photos. Such a value is tagged `[C:hw]` in the code, one chosen
  without a source `[S]`, and one not known `[U]`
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
- a DSP slot a registered build declares `Null` that the `dsp-null` row does not name (`<build id> <slot path>`);
- a node a pairing declares absent that the `node-absent` row does not name (`<board id> <node id>`).

The check cannot see a model that declares no `Fidelity`.

### The table

How to read it:

- Rows keyed by a TIKU crate (`ngfxe-node-tiku`, `ngfxe-ip-tiku`) are about the 6230's chip, `hwe` about the 9500's
  too. Rows keyed by `ngfxe-node-wd2`, `ngfxe-ip-wd2::sysctl`, `ngfxe-ip-wd2::sysicv` and `ngfxe-ip-wd2::timers` are
  about the 7610's.
- The six rows at their target describe a shortcut that target allows. `check-debt` reports them as rows that can
  close.
- "Own code" means the DSP runs its firmware's program (LLE, every phone's default). "The stand-in" is high-level
  emulation (`--dsp hle`).

<!-- DEBT-TABLE-BEGIN -->

| device | rung | target | what is simplified | what would show it | ported |
|---|---|---|---|---|---|
| `ngfxe-ip-upp::cbus` | L1 | L2 | A transfer to the power chip takes only its data bits' time; writes to bus device 5 are dropped. In WD2's form (the 7610's), a write with no start bit starts at its data's store, and the length register's bits 7:5 in a write with its start bit are kept and act on nothing. | A driver that times a transfer; a chip at device 5; a WD2 power chip that reads those bits. | yes |
| `ngfxe-pmic-uem::uem` | L1 | L2 | The ADC converts at once; the over-voltage and SIM-error interrupts never fire, nor, with the stand-in (which reports no transmit burst), the burst-timed battery sample. Any write to the day counter clears it, concluded from S60's software. | A scenario needing those; a measured battery curve; a document on the day counter. | yes |
| `ngfxe-ip-upp::brain` | L1 | L2 | DMA adds no time; only the request lines of the LCD, the camera, IrDA, the 9500's link to its application processor and, on the UPP2M, the main processor's sound exist. | A DMA from another peripheral stalls; a refresh near its timeout. | yes |
| `ngfxe-part-mem::nor` | L1 | L2 | Program and erase take a fixed typical time; one cut short by a reset still completes. | A reset mid-erase. | yes |
| `ngfxe-ip-upp::ctsi` | L2 | L3 | Timers are not cycle-accurate; a deep sleep stops only the main processor. | Anything that times a sleep. | yes |
| `ngfxe-ip-upp::ACCIF` | L1 | L2 | The FBUS UART sets no error bits and has no rate detection; IrDA is SIR only. The third port runs only on a board that wires it to another node (the 9500); it raises no interrupt, never reports its fault bit and runs whether or not its clock is on. | A driver polling a bit that never moves. | yes |
| `ngfxe-ip-upp::EBUSC` | L1 | L2 | Wait states, the flash write-enable and bus errors have no effect. | A flash write outside the driver's enable bracket. | yes |
| `ngfxe-ip-upp::LEAD3MMI` | L1 | L1 | The DSP memory interface's settings are latched, not applied. | Nothing the firmware reads. | yes |
| `ngfxe-ip-upp::DSPMIF` | L1 | L1 | DSP start and bank hand-overs are latched; bank ownership is not enforced. | Firmware that stops the DSP. | yes |
| `ngfxe-node-upp::scratch (8 blocks)` | L0 | L1 | A block with no model stores what is written and announces its first access. | A `SCRATCH` line on stderr; golden runs have none. | yes |
| `ngfxe-node-upp::rom.start` | L1 | L2 | The boot ROM's work between a reset and the firmware's first instruction is not modelled, and no document gives its time. On the phones with an application processor beside the cellular one it takes 600 ms: the other processor waits 500 ms for a silent modem to tell its restart. On every other phone it takes no time. | A measurement of the time on a phone; software that times a restart. | yes |
| `ngfxe-node-upp::rhea latch` | L0 | L1 | Own code: an undeclared DSP I/O port stores what is written. | A DSP waiting for a hardware-set bit. | yes |
| `ngfxe-ip-upp::uif` | L1 | L2 | The LCD link has no timing: its status always reads ready. | LCD words written faster than the link. | yes |
| `ngfxe-ip-upp::TESTIF` | L1 | L1 | Some pairings of the power-up self-test wiring are guessed. WD2's revision (the 7610's) reads zero from reset, and its pin functions' selects store and route nothing. | A self-test that depends on one; a driver that reads a select before writing it. | yes |
| `ngfxe-ip-upp::mbus-usart` | L1 | L2 | The 8310's and WD2's MBUS: a byte goes out and comes back at once; nothing else talks on the bus, so nothing arrives but the phone's own bytes and no receive error is raised; the bus counts as idle whenever the USART is on (inferred: the idle interrupt as a level), its idle time not counted. | A service tool or accessory on the MBUS; a driver that times a byte. | yes |
| `ngfxe-ip-upp::SIMIF` | L2 | L2 | Some SIM control bits are stored, not acted on. | A mute or removed card. | yes |
| `ngfxe-part-camera::camhwa` | L1 | L2 | The camera accelerator is emulated at its interface; stills use ngfxe's own JPEG encoder, at the quality the phone asks for and laid out as photos of a real 5140 are; the 5140's image sequence asks in a way not understood, and its photos are as High, or coarser where one would be larger than 118,784 bytes [S] (the phone has room for 120,000; how the real chip keeps to it is not known). Night mode takes four pictures' times and brightens a dark scene, up to a mean that is chosen [S]; its list's other registers are stored, with no effect. | A camera register read back. | yes |
| `ngfxe-part-camera::tcm8100` | L1 | L2 | The 6230's, the 6600's and the 9500's camera sensor: its sizes, the 6600's and the 9500's zoomed ones too, its formats, its test picture and its picture rate. The night setting's longer exposure takes four pictures' times and brightens a dark scene, up to a mean that is chosen [S]. White balance and the colour effects are stored, with no effect on the picture. In the raw format (high image quality) a cell's light is the square of the pixel; the exposure told after the picture is fixed but for night's, and the gain is fixed. | A picture whose tint the phone sets; a raw picture's shadows; a night picture of the real module. | yes |
| `ngfxe-part-camera::tsb-mx` | L1 | L2 | The 7610's and the 7710's camera module: its registers, its sizes, the header that counts its pictures, its test picture, its zoom and its JPEG stream as its driver takes it. The longer exposure takes four pictures' times in the 7610's night setting, and on the 7710, where it is always on, as many of them as the scene's light asks for; it brightens a dark scene, up to a mean that is chosen [S]. White balance and the other settings are stored, with no effect on the picture; the header holds nothing but the count; the pixels' order and the coder's quality steps are chosen. | A picture whose colours a setting changes; the driver's tables for a part above `0x52`. | yes |
| `ngfxe-ip-omap::w2fc` | L1 | L2 | The USB controller of the 6230, the 9500 and the 7710: its registers, the control endpoint and fifteen others each way, the requests it answers itself, its three DMA channels each way, a reset, sleep and waking. Its registers are TI's guide's, their addresses the driver's. On the 9500 and the 7710 its DMA requests go nowhere, as their drivers move the bytes themselves, and it works whatever clocks they give it. An endpoint set up with two buffers or as isochronous has one plain buffer; no frame is counted, nobody is woken by the phone, and a transfer by DMA takes no time of its own. | Sound or pictures over the cable; a driver that waits for a frame. | yes |
| `ngfxe-part-usb::isp1182` | L1 | L2 | The 7610's USB controller at its command and data ports, its four lines and its bus: every command its driver sends, the sixteen endpoints with their buffers and toggles, a reset, sleep and waking. Its commands are read from the data sheet of its sibling, the ISP1183; its own chip number is not known. DMA, the interrupts of the frames and isochronous packets of more than 64 bytes are not there, and nobody is woken by the phone. | A PC that keeps the phone from sleeping by its frames alone, or a driver that uses DMA. | yes |
| `ngfxe-part-usb::usbport` | L1 | L2 | The PC's port at the cable's other end: transactions at a full-speed bus's pace, one after another, with nothing lost on the wire. A device with nothing to send is asked again only once it has something; no frame is counted, no isochronous transfer is made, and a PC never puts the bus to sleep. | Sound or pictures over the cable; a PC that sleeps. | yes |
| `ngfxe-part-wireless::bluecore2` | L1 | L2 | The 7610's Bluetooth chip (ST's TJA4), the 6230's (CSR's BC213143A), the 9500's (its BC213143A-17) and the 7710's (its BC313143A11) at their UART and lines: the link's two packets, its start (its version, its persistent keys, a warm reset), sleep and wake, and a Bluetooth controller behind them with links, data, voice and pairing. Its version code is chosen [D]: the 7610's is one the phone's software knows, the 6230's one it does not, which has it write the address alone, the 9500's the revision a real one's radio gives, the 7710's any but the older chip's; the words the 9500's software reads out of the chip's memory are made up [S]; its boot and its waking take the 5 ms the family's next chip waits for its clock [S], its answer and busy times and the one to its ready message are chosen. A pairing is its outcome alone, no radio is modelled, and a voice link carries plain samples [S]. | A headset's voice as it sounds; a driver that times the chip. | yes |
| `ngfxe-part-wireless::lrb5` | L1 | L2 | The 6600's Bluetooth module at its six CBUS registers and its interrupt line, as the phone's driver uses them: its start, a write in its three steps, a read, sleep and wake, and a Bluetooth controller behind them with links, data, voice and pairing. Its start, wake, answer and idle times, its buffer's size and its address are chosen [S]. A pairing is its outcome alone, no radio is modelled, and a voice link carries plain samples [S]. | A headset's voice as it sounds; a driver that times the module. | yes |
| `ngfxe-part-wireless::tnetw` | L1 | L2 | The 9500's WLAN chip at its window on the bus and its three lines, as the phone's driver uses them: its identity, its EEPROM, its start, its settings, its memory's division, its commands and a search of the channels its domain allows. The program the driver lays into it does not run. No other station is there: a search takes the time it asks for and finds nothing, and no data goes through; a command that would join or make a network, or send, is answered and does nothing. Its address is made up, its start, answer and EEPROM times are chosen [S], and a write to the EEPROM is not kept with the phone. | A network in range; a driver that times the chip. | yes |
| `ngfxe-part-sim::minisim` | L1 | L1 | A built-in test SIM: fixed authentication, no SIM Toolkit. | A real network; SIM Toolkit menus. | yes |
| `ngfxe-dsp-hle-mdi::dsp_l1` | L1 | L2 | The stand-in has no neighbour cells, ciphering, measurement reports or call speech, and reports no transmit burst to the power chip. | Firmware waiting on a message it never sends; the power chip's burst-timed battery sample and its interrupt, which never come. | yes |
| `ngfxe-dsp-hle-mdi::dsp_l1.api-ram` | L1 | L2 | The stand-in reaches the mailbox RAM directly, not by bus accesses. | Nothing the firmware sees; bus accesses would move saved counters. | yes |
| `ngfxe-dsp-hle-mdi::dsp_l1.bank-peek` | L1 | L2 | The stand-in reads songs from the shared bank and the audio tables from the DSP image in flash through a peek of the MCU's view, ignoring ownership. | Enforcing ownership would refuse some of its reads. | yes |
| `ngfxe-dsp-hle-mdi::dsp_l1.sssr-latch` | L1 | L2 | The stand-in samples a timer-block bit directly. | A register read would move saved timer state. | yes |
| `ngfxe-dsp-hle-mdi::dsp_l1.sleep-port` | L1 | L2 | The stand-in calls the sleep controller directly. | Register accesses would move its sync points. | yes |
| `ngfxe-ip-upp::CODER` | L1 | L2 | Own code: no A5 ciphering keystream. | A network that ciphers. | yes |
| `ngfxe-ip-upp::SCU` | L1 | L2 | Own code: RF chip transfers complete at once. | A DSP that times a transfer. | yes |
| `ngfxe-ip-upp::RxM` | L0 | L2 | Own code: latches only. | The first DSP access to it. | yes |
| `ngfxe-ip-upp::MFI` | L1 | L2 | Own code: link transfers are instant; the transmit ramp is not applied. One fact of the FSMs is the node's: the TIKU node (the 6230) takes `MFIRXFSMPCR` as the RX program counter, the UPP node keeps the register a latch. On both a run ends at its program's control entry `0x0060003F`, and an RX run waits at `0x0180001F` for its open window's close (inferred from the 8310's sensitivity). The other control entries are not executed on either. On both the transmit FSM runs by rules fitted for the receive one: it takes a jump as an event, so the transmit interrupts come at other places than the program's own, and it goes on into the entry behind the jump, which the DSP left as its stack held it (the 8310's `0x52`). Now and then that word reads as an RF-bus write to any register; the 8310 loses a single frame to it. The transmit program's instruction set (`TxRun::Instructions`) takes the fit's place: the WD2 node runs by it, the other two do not yet. | A measured transmit level; a program that waits at a control entry; the instruction set on the UPP and TIKU nodes. | yes |
| `ngfxe-subsys-lead3::mfi.air` | L1 | L2 | Own code, network off: the receiver hears fixed-level noise. | Any signal. | yes |
| `ngfxe-subsys-lead3::later-forms` | L1 | L2 | Eleven of the DSP's instructions have bits that TI's manual of their time reserves and that its manual of a later core uses for other instructions. Which of the two a phone's DSP carries out where such a bit is set is not known. The apps take the older one, and the log names each address (`lead3     dsp goes on at`). Every other run ends there, with a message. The DSP of the 9500's and the 7710's application processor leaves the instruction out instead (`ngfxe-node-omap1::dsp-left-out`). | Nothing known: no phone's software has been seen to run one. A sound or a call that goes wrong, if the log has such a line. | yes |
| `ngfxe-ip-upp::uif.codec` | L1 | L2 | Own code: the audio link's enable conditions are assumed. | A sound started in a way they miss stays silent. | yes |
| `ngfxe-node-upp::speaker-amp` | L1 | L2 | A phone with a loudspeaker amplifier plays its loudspeaker path at the amplifier's level in the mix while the amplifier is on: a level matched to a measured loudness, not its own gain with the other phones' output stages. The 2300's plays 6.6 dB up and the 1600's 12 dB, each as loud as the 6610i's ringing tone, measured on both. | A ringing tone louder or quieter than the other phones'. | yes |
| `ngfxe-part-audio::aic23b` | L1 | L2 | The stereo codec of the 9500's and the 7710's application processor plays what its serial port brings, as that port's master and by the rates its manual lists; what is heard are its outputs behind the board's amplifier (`ngfxe-part-audio::lm4855`). Its line inputs are heard through the bypass, never recorded. The microphone's input and its side tone, the recording converter (silence), the de-emphasis, the wait for a zero crossing and the port as a slave are not modelled. | The microphone and the modem's sound through the application processor. | yes |
| `ngfxe-part-audio::lm4855` | L1 | L2 | The headset's and loudspeaker's amplifier of the 6220, the 6610i and the 7250i, fitted with the accessory line: what it plays where and its volume are followed for the FM radio on a headset. The step it holds for the phone's other sounds is not heard: they play by the power chip's volume alone. The 9500's and the 7710's play both of the headset's inputs by their step; their loudspeaker is heard at the codec's volume, without the amplifier's fixed 12 dB, and alone while it is on. | A sound whose volume the phone sets there; a loudspeaker too quiet or too loud beside the other phones'. | yes |
| `ngfxe-ip-upp::uif.wave` | L1 | L2 | The UPP2M's main processor sends its sounds five words at a time; how many the chip asks for at once is not known. The DSP's words are not heard meanwhile. | Firmware that counts on finer steps of the DMA's position; two sounds at once, one from each processor. | yes |
| `ngfxe-part-rf::helgo` | L1 | L2 | Own code: the RF chip's registers only store. | A register read expecting the chip's value. | yes |
| `ngfxe-part-rf::hagar` | L1 | L2 | Own code: the RF chip's registers only store, and a read goes unanswered but the identity's; the receiver's absolute gain is not measured, and how its steps split across the control words is provisional; the start of a tracking window is fitted. | A register read; a receive level the phone's own tuning reads otherwise; a build whose tracking the fitted start does not serve. | yes |
| `ngfxe-part-rf::mjoelner` | L1 | L2 | Own code: the RF chip's registers only store; the receiver's gain steps on a chosen reference, its level in each band fitted to one unit's calibration, and a measurement read answers a fixed value. | A register read expecting the chip's value; a receive level another unit's tuning reads otherwise. | yes |
| `ngfxe-part-rf::hugin` | L1 | L2 | Own code: the RF chip's registers only store, and nothing is read back; the receiver's gain follows the firmware's own level tables, not a phone's tuning. | A receive level a phone's own tuning reads otherwise. | yes |
| `ngfxe-node-upp::helgo-scheduled` | L1 | L2 | Own code: the Helgo's tuning comes from rules standing in for the SCU's scheduled frames, which go only to a die whose model takes them (the Mjoelner's). | A Helgo build that tunes a window only by a scheduled frame: a neighbour cell on another carrier. | yes |
| `ngfxe-node-upp::rx-delay` | L1 | L2 | Own code: the Mjoelner's, the HAGAR 5's and the Hugin+'s receive delays (from a sample's instant on the air to its word in the DSP's FIFO) are fitted to centre their builds' cell searches, not measured; the service manuals' RF chapters give the chains but no latency. | A measurement of a chain's latency; a build whose cell search the fitted delay does not centre. | yes |
| `ngfxe-pmic-uem::uem.dbus` | L1 | L2 | Own code: the power chip's DSP-side registers drive nothing. | A status the chip sets itself. | yes |
| `ngfxe-ip-upp::CDMA` | L0 | L2 | Own code: the channel decoder does not decode. | A DSP using its result. | yes |
| `ngfxe-ip-upp::sti.dsp` | L0 | L1 | Own code: DSP trace messages are framed by an assumed rule. | A misframed message. | yes |
| `ngfxe-ip-lead3::RHEA` | L0 | L1 | Own code: only the CPU domain stops at `IDLE`. | A DSP timer that should stop. | yes |
| `ngfxe-ip-lead3::lead3.page` | L0 | L1 | Own code: the DSP's private I/O pages are latches. | A DSP timer the firmware awaits. | yes |
| `ngfxe-ip-lead3::lead3.dma` | L1 | L2 | Own code: the DSP's own DMA, on the UPP phones, the 7610 and the 6600, takes one tick a word; the words move together at the transfer's end, and no transfer fails. | A transfer the firmware times. | yes |
| `ngfxe-ip-upp::mdi.irq` | L1 | L1 | Own code: mailbox interrupts follow an assumed rule. | Mail taken a run late. | yes |
| `ngfxe-ip-wd2::pda.dif` | L1 | L2 | The 6230's display port hands each FIFO word to the panel at once; its drained bit always reads set. | A driver that times a transfer; a slow panel. | yes |
| `ngfxe-ip-wd2::pda.ccp` | L1 | L2 | The camera port of the 6230 and the 7610 tells a picture's start and end by its status and interrupt; the picture's words pass to the copy engine together at its end, and its FIFO read by the MCU gives 0. | A driver that reads the FIFO itself or times a transfer. | yes |
| `ngfxe-ip-wd2::pda.mmc` | L0 | L1 | With no card in, the 6230's card port ends any command at once with the bit for no response, one that has no response too, raising its two interrupts. With one in, and on the 7610 and the 6600 always, commands and blocks take the bus's clock and chosen times for a block's access and store; one error bit and the slow clocks are chosen. | A driver that tells the error bits apart; a card's timing measured. | yes |
| `ngfxe-part-display::lcd.te` | L0 | L2 | The 6230's panel holds its tearing line high while TEON is on; no pulse per frame at the pin (its interrupt is the `ngfxe-node-tiku::tearing` row's). | Firmware that reads the line's level for an edge. | yes |
| `ngfxe-part-display::lcd.dcs16` | L1 | L2 | The panel of the 7610 and the 6600 takes the commands their drivers send, into a RAM of 176 × 208: four of them are accepted and do nothing, the contrast (`0x25`), the gamma curve (`0x26`), and `0x24` with one operand and `0xD0`, what these two set being unread; `MADCTL` is stored and not applied; pixels of 16 and of 12 bits are drawn, the two their drivers set, those of 12 bits widened by the driver's colour table and, where it sends none, by repeating each colour's top bits, which is supposed; in partial mode the rows outside the area are black, which is supposed too; scrolling is not modelled; the panel draws each pixel as it comes, at no pace of its own. Its status read (`RDDST`) answers from that state in a common DCS controller's layout, its booster bit set out of sleep and its gamma curve the first, both supposed. | A driver turning the picture with `MADCTL`, or using scrolling or another pixel format; the colours a contrast or a gamma curve would shift; what a phone shows beside its partial area; the exact shade of a 12-bit pixel on a phone whose driver sends no table; a picture that depends on the vendor commands; a driver that reads the booster or the gamma curve. | yes |
| `ngfxe-part-display::lcd.rgb` | L1 | L2 | The inner display of the 9500 takes the commands its driver sends over the port beside its picture's lines, and tells its status in a common DCS controller's layout. Its id is not known and reads 0, any other command is counted and ignored, and the gamma curve, which the phone's contrast setting chooses, changes no pixel. | A driver that goes by the id; how the contrast setting looks. | yes |
| `ngfxe-part-display::lcd.register` | L1 | L2 | The display of the 7710 takes the registers its loader and its driver write over the port beside its picture's lines, and tells its status as they want it, at once. Its id is not known and reads 0, so the phone sets the levels it has for an unknown panel; the levels change no pixel. The small picture of its partial mode, 640 × 48 in eight colours, stands in the glass's first rows with the rest black, which is supposed. | Where the small picture stands, which the phone shows while it charges switched off; a driver that goes by the id. | yes |
| `ngfxe-part-input::cop8` | L1 | L2 | The keyboard's controller of the 9500: its own program is not at hand, so what the phone's driver reads is made here: a byte for each key and for the lid, after a start the lid and the keys held. Its first byte's time after a reset, the time between two bytes and how many can wait are chosen, and its self-test's answers are not sent. | A driver that times the controller or runs its self-test. | yes |
| `ngfxe-part-input::tsc2046` | L1 | L2 | The touch screen's controller of the 7710 gives each result at once and the same each time: no noise, no settling. The contact's resistance and the one plate's against the other's are chosen, a finger presses always the same, a position with no touch reads 0, and so do its battery, auxiliary and temperature inputs. Its pen line has no pulse while a single position is measured, and the plates' drivers do not go off with the chip select. | A driver that goes by how firm a touch is, or takes a pulse of the pen line for one. | yes |
| `ngfxe-ip-lead3::lead3.api` | L0 | L1 | TIKU's die: the API control words are latches; a write to `API_IR` raises the net its node wires; no status bit is set. | Software waiting on a status bit. | yes |
| `ngfxe-ip-lead3::lead3.dsptimer` | L0 | L2 | Own code (TIKU's die): the DSP timer's registers are latches; it neither counts nor interrupts. | A DSP waiting on its timer. | yes |
| `ngfxe-ip-lead3::lead3.dspsio` | L0 | L1 | Own code (TIKU's die): the C-DSP's serial port's registers are latches; nothing is sent or received. The A-DSP's is the next row's. | A DSP waiting on a ready bit. | yes |
| `ngfxe-ip-lead3::lead3.pcm` | L1 | L2 | Own code (the 7610's die, TIKU's A-DSP, and the voice bus of the 9500's modem): the DSP serial port's frames come 8,000 a second while its control lets them and the DSP or the Bluetooth chip makes their sync, a word each way. The 7610's DSP serves them at its codec interface's frames; TIKU's port raises its two interrupts together, which of them is the received word's chosen [S]; its clock's rate, its first frame's time and its status bits are not the chip's. | A DSP that times the port or reads its status. | yes |
| `ngfxe-ip-tiku::gprscip` | L0 | L1 | The GPRS cipher block stores its key and control words and makes no keystream; data passes unchanged. | A network that ciphers GPRS. | yes |
| `ngfxe-ip-tiku::c349` | L0 | L1 | The unnamed block beside the 2G body stores what is written. | A DSP reading a value the block sets. | yes |
| `ngfxe-ip-tiku::xfer` | L1 | L2 | The A-DSP's transfer block moves a channel's words the moment it starts, through the A-DSP's own view of memory, and its end comes at once: a transfer takes no time. No status or error is ever raised. | A recording's timing; firmware that times a transfer or handles its errors. | yes |
| `ngfxe-ip-tiku::hwe` | L1 | L2 | The extensions for image and video of the 6230's A-DSP and of the 9500's application DSP (the DCT/IDCT, the motion estimation, the pixel interpolation) give H.263's transforms and sums, but TI never published their exact arithmetic: the transforms' rounding and the registers' timing are ngfxe's, so a clip's pixels may differ slightly from a real phone's. | A clip recorded or played on a real phone compared pixel by pixel. | yes |
| `dsp-null` | L0 | L3 | A slot declared `Null` holds its DSP in reset; no build declares one. | Missing DSP services. | n/a (a declaration, no model) |
| `node-absent` | L0 | L3 | A node of a two-node board declared absent holds its place: it sends nothing and what reaches it is dropped. No pairing declares one. | Everything the node does. | n/a (a declaration, no model) |
| `ngfxe-part-mem::nand-adapter` | L1 | L2 | The TIKU EDGE boards' NAND adapter completes a command at once over the node's medium `nand` (saved whole in `medium.nand`); bit 8 of a command is ignored, the only error is an address past the array, and the identity word and NAND id are chosen values. | A driver that times a command or reads the identity. | yes |
| `ngfxe-emu-bus::medium` | L1 | L2 | A medium no view maps (the 6230's NAND) is saved whole: 8.25 MiB in every snapshot and, but for its empty pages, in every rewind capture, up to 66 MiB in the default rewind ring of 8 (`REWIND_SLOTS_DEFAULT`). The NOR is saved as the chunks that differ from the die as laid. | A snapshot's or the rewind ring's size with a NAND; the time a save takes. | n/a (a section's layout, no model) |
| `ngfxe-node-tiku::latches` | L0 | L1 | A block on the boot's path with no model stores what is written and announces its first access. | A latch block's line on stderr; a driver waiting on a bit it sets. | yes |
| `ngfxe-node-tiku::rom.decrypt` | L0 | L1 | The boot ROM: the block cipher entry returns at once, the buffer unchanged. It holds only because the block at image `+0x13A` is blank on every die laid here. | A die dumped from a real phone, whose block at `+0x13A` is filled. | yes |
| `ngfxe-node-tiku::rom.cipher-init` | L0 | L1 | The boot ROM: the cipher's set-up entry returns at once, with no context made. | As `rom.decrypt`: a filled block at image `+0x13A`. | yes |
| `ngfxe-node-tiku::rom.f9a` | L0 | L1 | The boot ROM: the entry the 6230 calls to open a protected (OMA DRM) file returns at once, with nothing computed; what it does on the part is unread. | A protected file from a page or a message. | yes |
| `ngfxe-node-tiku::rom.status` | L0 | L1 | The boot ROM: the status entry returns `0x90` (the constant Nokia's x86 build of the 6230i uses); the part's value is unread. Bit 8 clear makes the security data read `0xFF`. | A die or feature needing the security data; the entry's other callers, which no boot reaches. | yes |
| `ngfxe-node-tiku::rom.number` | L0 | L1 | The boot ROM: the entry whose number the phone puts into its answer about the SIM lock returns 0, for which the phone says it has none; the part's number is unread. | A PC tool that reads the 6230's SIM lock. | yes |
| `ngfxe-node-tiku::boot-stage` | L0 | L1 | The on-chip boot stage leaves one bit, `SCR` bit 2 set at reset; its other effects are unread, and a ROM address no stand-in declares stops the run. | A block the stage leaves otherwise; firmware reaching another ROM entry. | yes |
| `ngfxe-node-tiku::mcu-clock` | L1 | L2 | The MCU runs on a 26 MHz reset clock until the firmware sets BRAIN's `SCR` bit 0, and on its PLL's fixed 123.5 MHz while the bit is set; writes to the PLL change nothing. Each instruction takes the ARM9TDMI's cycles: ARM's table, the load interlocks with the next instructions, a multiply's operand. | Software that programs the MCU's PLL; the reset clock's rate, which no TIKU document gives (13 MHz is the other reading). | yes |
| `ngfxe-node-tiku::mcu-memory` | L1 | L2 | The TI925T's caches are not modelled: every instruction fetched from the NOR or the SDRAM costs three quarters of a cycle more, the caches' misses averaged over them and set by JBenchmark 1.0's 2D and 3D shapes against a real 6230's, and code in the on-chip RAM nothing more; device and uncached accesses, the write buffer and the TLB's walks cost nothing beyond ARM's table. | A loop that stays in the caches (slower than on a phone) or code that misses more than the average (faster); anything timed by uncached memory. | yes |
| `ngfxe-node-tiku::idle-gate` | L1 | L2 | The MCU's clock stops at the idle routine's store to BRAIN's `CCR.CLEAR` naming bit 23, derived from the 6220's idle routine, not measured on a 6230; an interrupt either controller would deliver restarts it at once, with no restart time, and the stop is not counted. | A wake the phone takes time over; power accounting; firmware that stops at another store. | yes |
| `ngfxe-node-tiku::mcu-cp15` | L1 | L2 | The TI925T's CP15 waits for an interrupt on a write to `c15, c8, 0`, as QEMU's model does; TI's table (SPRU671) waits on `c7, c0, 4` and keeps `c15, c8, 2` for compatibility, which are here a cache operation that does nothing and an undefined instruction, and makes `c15, c8, 0` a read-only status, read here as 0 (its dirty-cache bit has no cache to report). 05.50 runs none of the three waits and reads the status once, in the routine at `0xA2E0` that stores the CP15 registers in a record (the read at `0xA314`). The model takes TI's table with the next TIKU behaviour change, or before another TIKU firmware or the 7710 needs it. | Firmware that waits with `c7, c0, 4` or `c15, c8, 2`, or reads the status's bits. | yes |
| `ngfxe-node-tiku::dsps-held` | L0 | L2 | Without LLE mode (the feature `dsp-lle`) both DSP cores are held in reset with their interfaces and shared RAM live; the power-state task never hears from them and resets the phone at 5.7 s of machine time (step 148.8 M). With LLE mode both run their own code, timed as the `dsp-timing` row says. | A run past that point without LLE mode; with it, anything timed by the DSPs' speed. | yes |
| `ngfxe-ip-wd2::brain.pda` | L1 | L2 | Own code (TIKU's die): the system controller keeps its rows; two status bits follow the clock switch's control bits, a third always reads 1, the rest read 0; nothing it gates is modelled but the MCU's stop (`CCR.CLEAR` bit 23) and its clock's source (`SCR` bit 0). | A wait on another status bit; a clock or reset the software relies on. | yes |
| `ngfxe-ip-wd2::icv` | L1 | L2 | Own code (TIKU's die): each interrupt line's sense (edge or level) is chosen where the software does not show it. | A source needing the other sense: lost or repeated interrupts. | yes |
| `ngfxe-ip-wd2::sdma` | L0 | L2 | Own code (TIKU's die and the 7610's): the system DMA is a store (each channel's `ID` reads what the boot checks); a channel routed to the display port moves its data at once, one on the card port a block as the port asks, one on the camera port a picture at its end, and those of the accessory block's rings (infrared) as the rings ask; the rest move nothing. | Another DMA's client: USB; a display driver timing its frame. | yes |
| `ngfxe-ip-tiku::tc` | L0 | L1 | Own code: the memory controller is a store (the LCD controller's words kept, their effect unknown); its copy engine is refused. | Software starting the copy engine or needing the LCD controller to act. | yes |
| `ngfxe-part-power::zocus` | L1 | L2 | The TIKU EDGE boards' current gauge reads the battery's current as it stands, not its mean over the period; the 9500's reads none, its node giving 0 mA. Both divisors read 1638 and the sleep clock's ticks a 50 ms unit inside the driver's window (`0x449`–`0xA6F`). The phone's own draw is taken as none with a full battery and as 15 mA with a charge chosen, whatever the phone does. Without an interrupt pin (the 6230's and the 9500's boards) its status reads back what was written, where the part sets it at a period's end. | A current that changes inside a period; a measured draw; a current on the 9500. | yes |
| `ngfxe-node-tiku::tearing` | L1 | L2 | The panel's tearing interrupt comes 60 times a second (a chosen rate), and only while the firmware waits for it. | A refresh timed by the panel's own rate. | yes |
| `ngfxe-node-tiku::lport` | L1 | L2 | The accessory block's third port, the Bluetooth chip's: a word leaves two byte-times after the one before it, its transmit interrupt comes as the ring runs empty, and the copy engine's request is up while three words wait, the least at which the 6230's driver takes a packet of every length whole [D]. | A driver that times the port, counts its interrupts or sets the request's level. | yes |
| `ngfxe-node-tiku::rhea-latch` | L0 | L1 | A DSP's I/O port no block declares is a 16-bit cell that stores what is written; its first access prints a line. | A `RHEA` line on stderr; a DSP waiting on a bit it sets. | yes |
| `ngfxe-node-tiku::dsp-shared-ram` | L0 | L1 | The RAM the two DSPs share at data word `0x200000` is 64 KiB, the smallest bank holding what the image reaches (up to `0x2041CC`); its true size is unread; an access past that reach prints a line. | A `SHARED` line on stderr. | yes |
| `ngfxe-node-tiku::ctsi-dsp-half` | L0 | L1 | In LLE mode: the CTSI's timing engine is the UPP's, driven by the UPP block's DSP half (the C-DSP its master); that half's interrupt masks stay at reset and its DSP requests read zero; the quarter bit is 12 system clocks; `CTSIPSFTCCWVR` is a store. | Reading the half's masks or requests as a TIKU DSP's; code writing `CTSIPSFTCCWVR` (a `[ctsi]` line on stderr). | yes |
| `ngfxe-node-tiku::dsp-routes` | L0 | L1 | In LLE mode: a CTSI request reaches a Lead3 vector only where the DSPs' handlers are read (bank 9 at vector 14 on both; on the C-DSP banks 5 to 7 at the UPP's vectors 7, 9, 10, 13 and 15 and MFI's requests at 2 and 3; on the A-DSP bank 2 at 12, bank 5 bit 5 at 4, bank 5 bit 15 at 6, bank 6 bits 14–15 at 5); others reach none, and nothing raises bank 6 for the A-DSP yet. | A DSP waiting on another CTSI interrupt: bank 8, its serial port. | yes |
| `ngfxe-node-tiku::mail` | L1 | L2 | In LLE mode: the mail interrupts, the MCU's mailboxes' and the DSPs' one in their shared RAM, are raised from the rings' cursors by the UPP's rule, not by a register the silicon has (no code shows one); a cursor moved outside its ring raises nothing; which of the DSPs' two lines each way is "there is mail" is a reading. | A record posted and taken back in one run; mail raised at another moment than the silicon's. | yes |
| `ngfxe-node-tiku::sleep-answer` | L1 | L2 | In LLE mode: the C-DSP's awake flag, in the DSPs' shared RAM beside their mailbox, rings the A-DSP as a post does, and a DSP's acknowledge of that line answers its peer. The C-DSP waits for the answer before each deep sleep, its interrupts off. Derived from 05.50's code, not measured on a 6230: during a sound the A-DSP writes nothing else that could end the wait, and with no answer the start-up tune held the C-DSP 4.4 s and the phone lost the cell. | The C-DSP held at `0x0258A7`, or asleep before the A-DSP has seen its flag; a DSP taking the other's mail twice. | yes |
| `ngfxe-node-tiku::radio-calibration` | L1 | L2 | In LLE mode: the receive chain's level calibration and the transmit lead are the UPP boards' (the RF die is the 6220's part). The chain's receive delay is fitted to centre the phone's own corrections after its cell search, not measured. | The bars' reading of the cell's level; a burst's timing at the network; a measurement of the chain's latency. | yes |
| `ngfxe-node-tiku::rxm` | L0 | L1 | The C-DSP: the RXM block (`+0x600`) is a latch block; no receive modem work is done. | A DSP waiting on it: a call, a received burst, a coded frame. | yes |
| `ngfxe-node-tiku::bif` | L0 | L1 | The BIF block (`+0xA00`) is a latch block. | A DSP waiting on it: a call, a received burst, a coded frame. | yes |
| `ngfxe-node-tiku::dsp-timing` | L1 | L2 | In LLE mode: the DSPs' waits use the UPP8M boards' numbers (NOR access and burst, shared RAM, instruction cache); TIKU's own memory timings are unread. | Anything timed by the DSPs' speed: when they report, how long a frame's work takes. | yes |
| `ngfxe-node-tiku::codec-sink` | L1 | L2 | In LLE mode: the codec interface runs its 8 kHz frames from its start, whether or not the UEME's converters are on; the A-DSP's five stereo pairs a frame are heard apart only while both converters and both of a headset's outputs are on, else as their mean; the microphone's sample goes in through the UEME's selected input at the board's own microphone's level in a call, in a video clip at the clip's (chosen, so that a clip is about as loud as a voice memo), and the headset's microphone is the same sound as the phone's; the earpiece's level against the loudspeaker's is chosen; the registers past the codec's (`+0x40`–`+0x58`) are latches. | How a headset's microphone sounds against the phone's; how loud a clip is against a memo; the loudspeaker's level against the earpiece's. | yes |
| `ngfxe-node-tiku::rom.encrypt` | L0 | L1 | The boot ROM: the cipher's other block operation returns at once, the buffer unchanged, so a block kept through it reads back unchanged through `rom.decrypt`. | A block the part enciphered, read from a real phone or a die dumped from one. | yes |
| `ngfxe-ip-wd2::sysctl` | L1 | L2 | The 7610's system controller keeps four of its set-and-clear rows, the DMA's request select among them; its clock status (`+0x20`) reads each switch done at once, by a rule chosen to fit the requests the boot and the cellular software pair with their waits (bits 25 to 28); its other words are not modelled. Before Timer5's first start the cellular software sets `SCR` bits 6, 5 and 4, waits for status bit 25 and clears bit 15, and never changes them again: what they switch is unknown. | A wait on another status bit; a clock switch the software times. | yes |
| `ngfxe-ip-wd2::timers` | L1 | L2 | The timers count from fixed clocks from reset: Timer0 to Timer4 at a quarter of the MCU's rate, 30.875 MHz on the 7610 and 26 MHz on the 6600, and Timer5, the sleep timer, at 32,768 Hz; no register that selects a timer's clock was found; how the prescaler and `DELTA` act and when a reload lands are chosen, no code reached showing them; that a single run stays at 0 once it has ended, until `COUNT` is written, is chosen too, no phone measured: on one that goes on past 0 when `MODE` 1 is written again, the phones' own software resets them now and then; one whose `COUNT` is written 0 ends at once, as the kernel's wait of 0 ms needs, where a count of 0 that `PERIOD` reloads waits a whole turn; a counter's request is a level while its `STATE` is set. | A driver that times a zero to the count; a prescaler other than 0; a clock change; a phone whose ended count is seen to move after `MODE` 1. | yes |
| `ngfxe-ip-wd2::sysicv` | L1 | L2 | The 7610's interrupt controllers: every source's line is a level, and `SOURCE` (`+0x14`) names the lowest-numbered enabled source requesting, an order chosen where the part's is unread; a bank's other words are not modelled. | Two sources requesting at once whose order matters; a source whose request is an edge; code reaching another word of a bank. | yes |
| `ngfxe-node-wd2::catch-all` | L0 | L1 | On the 7610's chip, a block with no model logs and counts each access; a read is zero. | A driver waiting on a bit of such a block. | yes |
| `ngfxe-node-wd2::amd-nor` | L1 | L2 | The 6600's HWID 8414 bulletin gives part 4347287 without a marking. The S29NS064J stands in on all four chip selects with its top boot sectors and fixed timings [S]. Software that knows only the chip of the earlier boards (up to 4.17.0) gets that one: the Am29BDS643G's sectors, the S29NS064J's timings, and the device code of the software's own list, since the Am29BDS643G's sheet names another. | A driver selecting by device id, sector layout or erase duration. | yes |
| `ngfxe-node-wd2::rom` | L0 | L1 | The 7610's on-chip ROM reads `0xFF` as data, as a unit reads it; only its declared entries run (the stand-ins below, version 2's column of the cellular software's table, which the die id chosen picks): a call to any other address stops the run, with a message, naming the address and the caller. | A call the cellular software makes to an entry not yet reached. | yes |
| `ngfxe-node-wd2::rom.prepare` | L0 | L1 | The 7610's on-chip ROM: version 2's preparation (row `0x54`), called before each cipher operation with the bus controller's page and the cipher's context, returns at once; what it prepares is unread, and its caller does not use its result. | A cipher operation whose result is used: a block the part enciphered. | yes |
| `ngfxe-node-wd2::rom.decrypt` | L0 | L1 | The 7610's on-chip ROM: the cipher's block operation the block reader uses (row 6) returns at once, the buffer unchanged; the block at the image's `+0x13A` is blank on every die laid here and fails its sum either way, so the reader's output is `0xFF` as the part's would be. | A filled block from a real phone, which would fail the sum here. | yes |
| `ngfxe-node-wd2::rom.status` | L0 | L1 | The 7610's on-chip ROM: the status entry (row `0x30`) returns `0x90`, the constant Nokia's x86 builds store in its place on the UPP's and TIKU's products, the same service tested by the same three-way switch; the part's value is unread. Bit 8 clear makes the security data read `0xFF`. | A die or feature needing the security data. | yes |
| `ngfxe-node-wd2::lport` | L1 | L2 | The accessory interface's third port, the 7610's Bluetooth chip's: a byte takes a byte-time, its transmit interrupt comes after each sixteen bytes the driver counts, its receive interrupt after each pair in, counted the same way [D]. On the 6600 its words are the Bluetooth module's voice: one each way every 125 µs while the module has a voice link [S], the line empty at once. | A driver that times the port or counts its interrupts. The 7610's own can leave RTS up where the last pair's interrupt meets its deferred call: Bluetooth then stays off, chosen in its menu or at the question before something is sent, until On is chosen or the thing is sent again. | yes |
| `ngfxe-node-wd2::gpio` | L1 | L2 | The PDA GPIO follows the board's direct keys, matrix column and current gauge. Floating inputs read 0. GPIO 23 has a low interrupt alone [D] and the physical connection to GenIO 10 is unconfirmed. | A card detect input or an edge the software waits for. | yes |
| `ngfxe-node-wd2::panel` | L1 | L2 | Both panels answer with id zero [S]. That selects the 7610 driver's class 1 and the 6600 driver's fallback class. The 6600's vendor setup commands have no effect. The panels are out of reset from power-on, with GenIO 4 unwired. | A driver that picks its commands by panel id, vendor colour settings or a panel reset. | yes |
| `ngfxe-node-wd2::dma-completion` | L1 | L2 | The 7610's DMA channel's completion is a level from the end of its transfer, at once, to the channel's next `COMMAND` store, a rule chosen to fit the kernel's handler, which acknowledges nothing in the interrupt controller. | A driver that waits on a transfer's time, or ends a completion another way. | yes |
| `ngfxe-node-wd2::camera` | L1 | L2 | The 7610's M-X and 6600's TCM8100MD give each picture to the DMA channel at its end. The gap is one tenth of a frame [S]. The modules' clocks and supplies are not modelled. | A driver that times a picture or its words. | yes |
| `ngfxe-node-wd2::card` | L1 | L2 | The card stays in the slot from the start, and an empty slot stays empty: on the phones the battery lies over it. Timings are chosen and the stop command's status bit is inferred. On the 6600's LP3928 either enable powers the card [R]. With the latch clock grounded the model leaves transfers unanswered unless EN1 is high and EN2 low [D, S]. It does not simulate latched data, floating enables or regulator settling. The 7610 keeps its single GPIO supply. | A driver that times the card or uses the shifter's latch. | yes |
| `ngfxe-node-wd2::kernel-stop` | L0 | L2 | The 7610's run stops with a message where the node lacks what the firmware asks: a CBUS transfer to a device the board fits no part at, a call into the on-chip ROM not declared. Without LLE mode its DSP is held and the cellular software resets the chip again and again, some 5 s after the kernel's first thread switch (reason `0x18`). | Any run of the 7610 past the kernel's first thread switch without LLE mode. | yes |
| `ngfxe-node-wd2::chip-reset` | L1 | L2 | A chip reset the software asks (4 or 8 to `CTSIARR`) is made at the end of its step and takes no time. The SDRAM and the RAMs on the chip keep their contents, which is read from the boot code alone [D]. The parts beside the chip (the panel, the RF die, the camera module) run on. The chip's own watchdog, which could ask a reset too, is not modelled. | A driver that expects a part beside the chip to be reset with it, or software that hangs with the chip's watchdog on. | yes |
| `ngfxe-node-wd2::accif` | L1 | L2 | The accessory interface of the 7610 and the 6600 is the UPP's block at the same offsets of their 2G body: its FBUS UART, the FBUS cable's port on the board's test pads, and its IrDA path, its five lines the CTSI sources the UPP wires (`0x15`, `0x16`, `0x17`, `0x0F`, `0x14`) by the UPP's numbering, the Bluetooth chip's port among its stores but for its rings (row `ngfxe-node-wd2::lport`); with no chip there nothing waits to be sent. On the 6600 the infrared ring's two further lines are sources `0x13` and `0x12`, which its driver serves. When they fire is chosen: the first as the ring runs empty, whatever count `RBTXICWR` holds, the second at every byte heard [S]. Slow infrared alone, and no byte is ever received in error. | A driver timing the FBUS's or the infrared's bytes, or refilling the ring before it is empty. | yes |
| `ngfxe-node-wd2::ctsi` | L1 | L2 | The 7610's CTSI is the UPP's block at the same offsets of its 2G body: 68 interrupt sources where the 7610's software lists 67 (the UPP's group 2 bit 6 beside them); the registers its code reaches past the UPP's table (`+0x46`, `+0x4A`, `+0x4C`, `+0x66`, `+0x68`, `+0x10A`, `+0x10C`, `+0x11A`) read 0 and drop writes, counted as unknown; its two outputs reach both interrupt controllers as levels at the sources the kernel names for them (25 and 26). | A driver reading one of those registers or using that source; a cascade that latches. | yes |
| `ngfxe-node-wd2::dsp-held` | L0 | L2 | Without LLE mode (the web's machine module), the 7610's DSP is held: its core is not built. | Anything the cellular software asks of the DSP in such a build. | yes |
| `ngfxe-node-wd2::dsp-routes` | L1 | L2 | In LLE mode, a CTSI request reaches the 7610's DSP only where its program's handlers serve it: the UPP's nine routes, read on its handlers (group 1 bits 0–2 at vector 12; group 4 bits 0–1 at 14, bit 4 at 6, bit 5 at 4, bits 8–11 at 9; group 5 bits 2–4 at 7, bits 0–1 and 12–13 at 13, bits 7–8 at 15; group 6 bits 0–10 and 12–13 at 10), and the MFI's two requests at vectors 2 and 3, as the UPP's; other requests reach none. | A DSP waiting on a request its handlers mask and do not serve (group 4 bits 6, 7 and 14), or on one no handler reads. | yes |
| `ngfxe-node-wd2::dsp-timing` | L1 | L2 | The 7610's DSP takes the UPP8M boards' timing: the PLL's 13 MHz reference until DSPPLL's lock, then 156 MHz, the UPP8M's memory waits and instruction cache. | Anything timed by the DSP's instructions against the MCU's. | yes |
| `ngfxe-node-wd2::dsp-map` | L1 | L2 | The 7610's DSP map is read from its program and partly chosen: the MCU's window onto the DSP's large RAM is taken linear past the boot block it holds, the RAM below that window and the 32 KiB at `0x040000` are the DSP's alone, the phone's SDRAM shows from the large RAM's end to the flash window, for data alone, the flash window reaches to the top of the program space, and the reset vector's page is an alias of the page the MCU writes the vector table to. | An MCU access to the DSP's RAM outside the boot's copies; a DSP read past the program's sections. | yes |
| `ngfxe-node-wd2::mfi` | L1 | L2 | The 7610's modem front end, on the DSP's side, is the UPP's block at the same offset of its 2G body, its SIO-A reaching the power chip's DBUS registers; its receive and transmit paths and its sequencers run by the UPP's rules, with TIKU's facts for the sequencers, which the 7610's programs follow too: `MFIRXFSMPCR` is the receive sequencer's program counter, and the word `0x0060003F` ends a run. With the built-in network on the air the cell's bursts reach the receiver and the phone's reach the network through the radio's join; with none, the receiver hears noise of one level on every channel, whatever gain the DSP sets. The transmit sequencer runs its program by the instruction set; the receive one still runs by the rules fitted for the UPP. The entries for the converters, the pins and the ramp, and the writes to the power chip, are passed. | A power-chip reading timed to a burst. | yes |
| `ngfxe-node-wd2::rf-die` | L0 | L1 | The RF die is out of reset from power-on, with its reset line unwired. A queued serial frame stays in the registers on the 7610's Helgo. The 6600's Mjoelner takes it at the timing engine's compare; its chain delays there, its receive delay and its transmit lead are those fitted to another Mjoelner on another board [S]. | A driver that resets the die, or a window or burst tuned by a queued frame. | yes |
| `ngfxe-node-wd2::idle-gate` | L1 | L2 | The MCU stops at the store to the system controller's `CCR.CLEAR` naming bit 25, which ends both of the cellular software's sleeps, read from its code and not measured on a phone. An interrupt either controller would deliver restarts it at once. The other clocks the deep sleep switches off (`CCR` bits 20 and 29, `SCR` bits 3 and 10) keep running, and a clock's stop and start take no time. | A wake the phone takes time over; power accounting; software that relies on one of those clocks being off. | yes |
| `ngfxe-node-wd2::mcu-clock` | L1 | L2 | The MCU runs at a fixed rate from reset, 123.5 MHz by default or the board's rate (104 MHz on the 6600). PLL writes and the clock switch change nothing. Each instruction takes the ARM9TDMI's cycles: ARM's table, the load interlocks with the next instructions, a multiply's operand. | The boot's waits before the PLL is set; anything timed by counting instructions. | yes |
| `ngfxe-node-wd2::mcu-memory` | L0 | L2 | The TI915T's caches are not modelled, and nothing stands for their misses: an instruction fetched from the NOR or the SDRAM takes the ARM9TDMI's cycles alone, as one in the on-chip RAM does, and device and uncached accesses, the write buffer and the TLB's walks cost nothing beyond ARM's table. No 7610 run has measured what the misses cost. | Anything timed against a real 7610's MCU: a benchmark, a game's frame rate, code that misses the caches often (faster here). | yes |
| `ngfxe-node-wd2::codec` | L1 | L2 | The 7610's codec interface is the UPP's block: its frames come, 8,000 a second, while the cellular software gives it its clock or the DSP holds that clock on, whatever converters the power chip has on. It is taken as started from reset. The DSP's sound reaches the host in one channel, as the phones' headsets have one. The microphone's sample goes in through the input the power chip selects, at the level of the phone's own microphone in a call, and a headset's microphone is given the same sound. The earpiece's level against the loudspeaker's is chosen. | How a headset's microphone sounds against the phone's; the loudspeaker's level against the earpiece's. | yes |
| `ngfxe-node-wd2::trace-order` | L0 | L1 | The 7610's trace window takes a wide store least significant byte first: the kernel's text and the cellular software's strings read right so, while the software's binary blocks, which it swaps word by word before storing, print word-reversed. The window's own order on the chip is not known. | A binary trace message read by its fields. | yes |
| `ngfxe-node-wd2::pup` | L1 | L2 | GenIO rocker inputs use the UPP's selector and edge model [D]. Line modes for interrupt lines 0 and 1 remain unknown: both raise on either edge where a Bluetooth chip's CTS is on one [D]. The other board inputs are incomplete. | A driver waiting on a board input on a GenIO pin no model here drives. | yes |
| `ngfxe-node-wd2::sti` | L1 | L2 | The 7610's STI is the UPP's window at the same offset of its DSP side: its registers store what is written and bit 8 of `STICR0` reads set, so the cellular software's reset routine's poll of it ends at its first read; what the bit means, and the trace the port would send, are not known. | A wait on the bit that takes time; anything read back from the port. | yes |
| `ngfxe-node-omap1::catch-all` | L0 | L1 | On the 9500's application processor, a block with no model logs and counts each access; a read is zero. | A driver waiting on such a block. | yes |
| `ngfxe-node-omap1::bus-abort` | L0 | L1 | On the 9500's application processor, an access nothing decodes is counted and reads zero, where the chip's bridges end one with an abort and an interrupt. | Software that probes for a part. | yes |
| `ngfxe-node-omap1::cascade` | L1 | L2 | On the 9500's application processor, the second interrupt handler's two outputs both reach the first one's source 0: TI's texts name one or the other. | An interrupt of the second handler set to the fast one. | yes |
| `ngfxe-node-omap1::chip-reset` | L1 | L2 | A reset of the 9500's application processor, by its software, its watchdog or the modem's reset line, takes no time and begins at the stand-in for the boot code (row `ngfxe-node-omap1::boot-block`). One of the processor's core alone stops the run with a message. | Software that resets the core alone, or that times a restart. | yes |
| `ngfxe-node-omap1::dma-move` | L1 | L2 | On the 9500's application processor, the DMA's data move at one time, at a burst's start. | Software that changes a buffer the DMA is reading. | yes |
| `ngfxe-node-omap1::dsp-boot` | L1 | L2 | The boot ROM of the DSP of the 9500's application processor is not at hand: what TI says it leaves behind for each boot mode stands in its place and takes no time. Of its words the tables of the AMR speech coder are known, by the coder's standard; a read of any other word is logged and stops the DSP. | A program that calls the ROM, or reads a table of it that no phone's program has shown. | yes |
| `ngfxe-node-omap1::dsp-ports` | L0 | L1 | The DSP of the 9500's application processor: its side of the pins and the UARTs answers nothing. | A program of the DSP that uses them. | yes |
| `ngfxe-node-omap1::dsp-beat` | L1 | L2 | The two processors of the 9500's application processor exchange plain memory a microsecond at a time, and the DSP's memories have no waits. A program the MPU changes in memory under a DSP that has run it is read as it was until the DSP clears its instruction cache. | Two programs that race over one word of memory; the DSP's speed. | yes |
| `ngfxe-node-omap1::dsp-left-out` | L0 | L2 | Where the DSP of the 9500's application processor meets an instruction whose effect ngfxe does not know, the real DSP would carry it out and the apps leave it out: it changes nothing, and the program goes on behind it. That helps where a value is missing. Where the instruction moves a pointer, the DSP can lose its way, and the run then ends with a message. The log names each address (`dsp       leaves out`), and a saved phone keeps the count. Every other run ends at the instruction, with a message. | A sound or a film that plays wrong or nearly silent, for as long as the program meets the instruction, or that ends the run. | yes |
| `ngfxe-node-omap1::boot-block` | L0 | L2 | The boot code of the 9500's DiskOnChip is in no firmware package. A short program of ngfxe's own sets the clocks, stops the watchdog, tells the modem that the start has begun, waits for its boot command and enters Nokia's loader, which it finds in the DiskOnChip and which is in memory at once. In a version the tests don't run it also raises the line that says ready to the modem from the start, as the modem's software of 4.43 and 4.44 hears nothing before; the tested versions start without it. Its other statuses and its test modes are not there. | A start in a test mode. | yes |
| `ngfxe-node-omap1::scan-out` | L1 | L2 | The inner display of the 9500 shows what its picture's memory holds when ngfxe draws it, not line by line as the panel gets it, and only a picture of 16 bits a pixel: any other is black. | Tearing; a program that sets another pixel format. | yes |
| `ngfxe-node-omap1::card` | L1 | L2 | A memory card is in the 9500's slot from the start, and an empty slot stays empty. The times a card takes to find, store and erase a block are chosen. | A card put in or taken out while the phone runs; a card's speed. | yes |
| `ngfxe-node-omap1::camera` | L1 | L2 | The 9500's and the 7710's camera gives its pictures at the module's 15 or 30 a second, whatever its clock's rate; the gap between two, where in it the next one's signal rises, and the blanks around a picture's lines are chosen. Its clock and its output's switch stop a picture under way at once. The converter between the 7710's camera and its processor passes every byte on. | A driver that times a line. | yes |
| `ngfxe-node-omap1::memory-waits` | L1 | L2 | On the 9500's application processor the SDRAM's waits are counted behind the processor's caches and write buffer, by times measured on a phone, and those of the DiskOnChip's bus by the phone's own settings of it. The on-chip memory's and the peripherals' are not, and the DMA's, the LCD controller's and the DSP's traffic slows nothing. | A driver's register accesses (faster here). | yes |
| `ngfxe-node-omap1::xabus` | L1 | L2 | The voice bus between the 9500's two processors carries a word each way a frame. Its 12 MHz clock is taken as running whenever frames come: the line by which the modem asks the application processor for it is not joined. | A modem that waits for the clock; a deep sleep of the application processor while the modem uses the bus. | yes |
| `ngfxe-part-mem::docg3` | L1 | L2 | The 9500's DiskOnChip keeps the registers of its protection, its DMA request and its clock without acting on them; its boot block is blank; reading, writing and erasing take chosen times. | A tool that protects a partition; a transfer by DMA. | yes |
| `ngfxe-ip-omap::omap1.intc` | L1 | L2 | The 9500's application processor: an interrupt reaches the handler and the processor at once; the handler's idle mode is a kept bit. | A driver that counts a handler's clocks. | yes |
| `ngfxe-ip-omap::omap1.timer` | L1 | L2 | The 9500's application processor: a timer's load or prescaler written while it counts acts from the next load, or at once, where TI leaves both undefined. | Software that changes a running timer. | yes |
| `ngfxe-ip-omap::omap1.timer32k` | L1 | L2 | The 9500's application processor: two writes of a register of the 32 kHz timer closer than a sleep clock both act, where TI asks software to wait. | Software that skips the wait. | yes |
| `ngfxe-ip-omap::omap1.rtc` | L1 | L2 | The 9500's application processor: the real-time clock's busy time is a whole sleep clock, an access in it counts, and it starts and stops at once. | A driver that times the busy bit. | yes |
| `ngfxe-ip-omap::omap1.watchdog` | L1 | L2 | The 9500's application processor: the watchdog counts by its table, its writes take effect at once. | Software that times a write. | yes |
| `ngfxe-ip-omap::omap1.clkm` | L1 | L2 | The 9500's application processor: a clock's new divider or gate acts at once. While the MPU idles its timers' clock stands where the software says so (`IDLTIM_ARM`); the same bits for the watchdog as a timer, the 32 kHz timer and the reference clock, the peripheral clock, the interfaces and DPLL1 are kept and act on nothing. | A driver that relies on one of those clocks being off. | yes |
| `ngfxe-ip-omap::omap1.dpll` | L1 | L2 | The 9500's application processor: DPLL1 locks at once. | A boot that times the lock. | yes |
| `ngfxe-ip-omap::omap1.ulpd` | L0 | L2 | The 9500's application processor: the power-down block gauges the sleep clock against 12 MHz; its deep sleep, its set-up counters and its clock requests are kept bits, the 48 MHz clock always on. | A deep sleep. | yes |
| `ngfxe-ip-omap::omap1.dsp.dma` | L1 | L2 | The DSP of the 9500's application processor: its DMA moves a frame, or an element with an event, at once at its start and takes the least time TI gives for the memories and ports it reaches, a chosen one for memory outside the DSP; packing and bursts change nothing. A block that waits for the software's word still reads as enabled. | A transfer timed against the DSP or another master; a program that polls the enable bit between two blocks. | yes |
| `ngfxe-ip-omap::omap1.dsp.intc` | L1 | L2 | The DSP of the 9500's application processor: an interrupt reaches its second handler and the DSP at once; the handler's idle mode is a kept bit. | A program that counts the handler's clocks. | yes |
| `ngfxe-ip-omap::omap1.dsp.mmu` | L1 | L2 | The DSP of the 9500's application processor: its memory management unit walks no tables in memory: with the walk on, an address no entry covers ends as a fault. | A driver that keeps the DSP's map in tables. | yes |
| `ngfxe-ip-omap::omap1.dsp.timer` | L1 | L2 | The DSP of the 9500's application processor: a timer's load or prescaler written while it counts acts from the next load, or at once, where TI leaves both undefined. | A program that changes a running timer. | yes |
| `ngfxe-ip-omap::omap1.latches` | L0 | L1 | The 9500's application processor: the memory controller, the bridges, the pin configuration and the UART switches keep what is written and act on nothing but the UARTs' clock choice; of the DSP's port and clock manager the boot mode, the byte order and the DSP's clocks act. The die's number reads 0. | Software that reads a status there; a pin set to another block. | yes |
| `ngfxe-ip-omap::omap1.gpio` | L1 | L2 | The 9500's application processor: an input counts at once, without the four clocks of its capture; one nobody drives reads 0. | A pulse shorter than the capture. | yes |
| `ngfxe-ip-omap::omap1.mpuio` | L1 | L2 | The 9500's application processor: the keyboard's debouncing is a time, not the chip's sampling. | A key that bounces. | yes |
| `ngfxe-ip-omap::omap1.uart` | L1 | L2 | The 9500's application processor: the UARTs run characters at their rate, the third one the infrared's frames too; a frame's end by a tagged byte, a frame broken off, the automatic baud rate, the software flow control and the sleep mode are kept bits. | A driver that ends its infrared frames so; a chip whose rate is found by itself. | yes |
| `ngfxe-ip-omap::omap1.dma` | L1 | L2 | The 9500's application processor: the system DMA takes a chosen time an element, whatever memory it reaches, and moves a burst at once at its start; packing and the ports' priorities change nothing. | A transfer timed against another master. | yes |
| `ngfxe-ip-omap::omap1.uwire` | L1 | L2 | The 9500's application processor: the serial port to the displays shifts a word at once at its end. | A display that times its clock. | yes |
| `ngfxe-ip-omap::omap1.i2c` | L1 | L2 | The 9500's application processor: the I²C port is a master alone, one byte ahead, its bus free of other masters. | A chip that addresses the processor; a chip that stretches the clock. | yes |
| `ngfxe-ip-omap::omap1.mmc` | L1 | L2 | The 9500's application processor: the memory card controller sends commands and blocks at its clock's rate over one data line. When its FIFO's next word leaves for the bus, what a block of another length than its own does and the clocks between a command and its response are chosen; its block length register does not count down. The SPI modes, the stream commands and the system test are kept bits. | A driver that uses four data lines, streams or the SPI mode. | yes |
| `ngfxe-ip-omap::omap1.camera` | L1 | L2 | The 9500's application processor: the camera interface takes a camera's bytes in pieces of up to 96 words, so its peak counter shows a piece, not what the DMA left waiting. That the flags of the FIFO and of the lines are set only with their interrupt on, a threshold of 0 and what a read of the empty FIFO gives are chosen; its registers answer without its clock. | A driver that tunes its threshold by the peak counter. | yes |
| `ngfxe-ip-omap::omap1.lcd` | L1 | L2 | The 9500's application processor: the display controller counts frames; a line's time and its palette come with the picture. | Software that waits for a line. | yes |
| `ngfxe-ip-omap::omap1.mailbox` | L1 | L2 | The 9500's application processor: a mailbox's word and interrupt reach the other processor at once. | The two processors racing for one mailbox. | yes |
| `ngfxe-ip-omap::omap1.mcbsp` | L1 | L2 | The 9500's application processor: the buffered serial ports move words at the sample-rate generator's rate, or at the bit clock and frame syncs of a device that is the master; the frame generator, the companding and the multichannel mode are kept bits. A frame that finds no word to send sends none, where the chip repeats the last. | A device that needs the port's own frames. | yes |
| `ngfxe-ip-omap::omap1.mcsi` | L1 | L2 | The 9500's application processor: the two voice ports move words a frame at a time, as the clocks' master or by the far side's frames; the sync's shape, place and polarity are kept bits, and a frame that is too long is flagged when the next begins. The second is joined to the modem's voice bus, the first to nothing yet. | A Bluetooth headset. | yes |
| `ngfxe-emu-factory::start-up-reason` | L0 | L1 | The 7610's factory writes the start-up reason its C: drive's first start reads, 105, by the PERM server on the FBUS cable, after the factory set: the one answer on which the phone formats the drive. Which value the line wrote, and how, is not known. The phone's own code writes 100 once that first start has restored its factory settings, so later starts keep the drive. | A first start that depends on another reason; a phone whose drive was laid formatted. | yes |
| `ngfxe-emu-factory::mode-change` | L0 | L1 | The 7610's factory leaves out the change to mode 5 that its package orders before the factory set, and the variant's version read before it: no reset into a mode is modelled. | A factory set that acts otherwise in that mode. | yes |
| `ngfxe-emu-factory::product-profile` | L0 | L1 | The 7610's factory does not restore the product code's product profile (`default.pp`), which Phoenix writes through the phone after the factory set: its server and message are not read. | Anything set by the profile's twelve elements. | yes |
| `ngfxe-emu-factory::engine-factory-set` | L0 | L1 | The 9500's factory lays the modem's image, its made records (the receive tuning and the product profile) and the application processor's files, then answers the start-up assistant as it stands. The factory set its package orders before the flashing is left out. | Anything the factory set writes. | yes |
| `ngfxe-emu-factory::die-cache` | L1 | L2 | The factory's die cache keeps one directory per build, named by the factory's revision (`r3`, `make::rev_dir`) whatever a procedure's own revision is: a bring-up procedure's new revision (the 7610's `dct4-wd2`) makes its die again in that directory, and `ensure` removes the earlier revision's die once its key no longer matches (`make::cached`). | Keeping a bring-up build's dies of two procedure revisions side by side. | yes |
| `ngfxe-emu-factory::power-press` | L1 | L2 | The 7610's factory presses the power key for two seconds at each start, a length chosen past the boot's one check of the key, 1.06 s after power-on, where a phone already let go switches itself off. The board's own press, which the apps and a command line without `--power-hold` take, is the same two seconds. | A 7610 started with a shorter press (`--power-hold` under 27.43 M steps): it switches itself off at 1.06 s. | yes |
<!-- DEBT-TABLE-END -->
