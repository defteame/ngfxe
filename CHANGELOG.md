<!-- SPDX-License-Identifier: MPL-2.0 -->

# Changelog

The notable changes of each release, newest first, each under `## <version> — <date>`.

## 0.5.1 — 2027-01-01

An update of the Android app alone. The web app and the Windows programs stay at 0.5.0.

- The Android app now has what the Windows and web apps have, except PC tools. Use the Windows or web app for them.
- The device's camera can be the phone's.
- The device's microphone can be the phone's.
- *Phone content* shows and saves the phone's files, contacts, messages and calendar.
- The app builds flash images from Nokia's firmware files.
- Pictures and sounds can be added to a multimedia message, and files to an e-mail. Java games can be offered over the
  air, and contacts and calendar files added for synchronising. Before, the buttons for that did nothing.
- The log, a message the phone sent, and the synchronised contacts and calendar can be saved.
- Screenshots go to *Pictures/ngfxe*, where the device's gallery shows them.
- *Open folder* shows a phone's folder in Android's Files app, to look at and to copy from.
- A file shared to ngfxe from another app, or opened with it, goes to the running phone.
- Saves go where you say, and one that Android cut off is named at the next start, to be made again.
- A built-in skin can be duplicated and exported, and Back in the skin editor leads to the list of skins.
- *Fit* takes all of a phone's screen: a 6600 in full screen is about a fifth larger.
- A tap on a phone's key counts once. On devices with an older Android web view it counted twice, and the next key was lost.

## 0.5.0 — 2027-01-01

Two more phones, the Nokia 9500 Communicator and the Nokia 7710, in the web app, the desktop app and on the command
line. Each has a skin of its own, and ngfxe builds the flash image of each from Nokia's packages.

- The Nokia 9500 (RA-2) runs its firmware 5.22 with Series 80: the desk and its programs on the large display, calls,
  text messages, the web over GPRS, documents, sheets and slides, the camera with video clips, music, films and the
  voice recorder. (#107)
- The 9500 opens and closes. Closed, it is a telephone with a small display and keys of its own; open, it has its large
  display and its keyboard. *Open lid* and *Close lid* do it, or F8.
- The 9500 starts closed, and ngfxe switches its telephone on for you. Its small display stays dark for about 50 seconds
  until then.
- *Fast start* is on for both. What you choose yourself in *Configuration* counts for every phone.
- A new 9500 gets the operator's settings about two minutes after its first start.
- Your computer's keyboard types on the 9500's, sign by sign, whatever your layout. F1 to F4 are the buttons beside the
  display, Alt with 1 to 8 opens its programs, and F6 leaves the phone.
- In full screen a short Esc is the open 9500's own Esc key, where the browser gives it. Esc held leaves full screen.
- The Nokia 7710 (RM-12) runs its firmware 4.10 with Series 90 and has a touch screen: a finger or the mouse is its pen.
  Calls, text messages, the web over GPRS, the camera with video clips, music, films and the voice recorder work. (#98)
- The 7710's FM radio, *Visual Radio*, plays with a headset plugged in, in mono.
- Both are held sideways, so on a phone's screen the page lies on its side. *View* chooses between the whole phone and
  its screen and keys alone, both larger.
- With *Screen and keys*, the 7710's keys are at both sides of the display or in a row below it. A key with a blue sign
  at the lower right changes it.
- For small things on the 7710's touch screen there is *View › Precise pen*: a glass over your finger shows the display
  under it larger.
- With *Screen and keys*, two fingers make the display larger and move it, and one finger presses it as before. With a
  mouse, turn the wheel over it with Ctrl held.
- On a computer, the mouse wheel over the display presses the up and down keys, and scrolls a display that is larger
  than its place.
- Each has a memory card in its slot from the start, Bluetooth with *ngfxe PC*, and a USB cable; the 9500 has infrared
  too. Files, contacts and apps go both ways.
- Contacts and calendar are synchronised over the USB cable or Bluetooth, from the phone.
- *Phone content* has their files, contacts, messages, calendar and to-do list, and the 9500's notes.
- They take their time and date from the network.
- They have two processors each, and need a faster computer than the other phones. In the desktop app and in the browser
  they can fall behind real time.
- The desktop app uses a second processor core in calls on a computer with at least 6 logical processors. Chrome, Edge
  and Firefox use one from 8, and Safari on a Mac sometimes does. The first seconds after you answer run closer to real
  time.
- Building the image of one takes some minutes, as the phone's first start is run for it. The 9500's also takes the
  installer of a Nokia 9300, which has the program that writes the phone's disk.
- Their images are two files with one name, `.nor` and `.nand`. Import both together.
- What does not work yet is in [the known limitations](docs/reference/known-limitations.md#the-nokia-9500-communicator).

### The Android app

- ngfxe runs on Android 10 or later (64-bit ARM), as an early version with a release page of its own. It runs every
  phone, but ringing and calls are slower than on the real ones, most of all on the 7710 and the 9500.
  [The guide](docs/guide/running-ngfxe.md#the-android-app) says how to install it and how fast each phone is.

### Every phone

- In the desktop app, most phones need less of your computer's processor than before.
- A click on a button of the page gives the keyboard back to the phone. Before, the next digits you typed were lost, and
  the space bar pressed the button again.
- Two keys typed quickly after a click both reach the phone. A click made right after fast typing comes after the text.
- The same key pressed twice quickly is read twice, also where the phone runs slower than real time.
- Keys pressed with the computer's keyboard and the mouse at the same time no longer stay down, and none of them is
  lost.
- Every phone with a ready-made image has an address that opens it: `app.ngfxe.com/try/3100`, for example.
- In Firefox, the page's memory grows much less while a phone runs: with the 3100 by 199 MB an hour, where it was 622,
  and with the 6230 by 114, where it was 395.
- In Firefox, a phone started just as the page had loaded for the first time could fail to load. It loads now.
- When the browser refuses the web app its storage, the phones' pictures and the parts of the page load from the site.
  They could stay missing until the page was loaded again.
- Chrome keeps the web app for use offline also with little room on the disk. With less than about 4 GB free, that could
  fail without a word.
- The web app needs less memory to load a ready-made image and to save a phone.
- With pages as their sites serve them, a site that moves you to `https://` opens. DuckDuckGo's results and others sent
  the phone round without end.
- Settings that you sent before the phone had registered are taken by it now.
- A business card sent to a 6220 or a 7610 within its first 15 seconds is no longer lost.
- A photo taken just before the 6600 or the 7610 is closed is kept. Before, it could be missing when the phone was
  opened again.
- Some snapshots of phones with a memory card could not be opened later, mostly in the browser. Snapshots saved from now
  on open.
- *Fast start* may last two minutes of the phone's time instead of one.
- In Safari, and in every browser on an iPhone or iPad, a snapshot saved while a phone started with *Fast start* could
  be lost if you closed the page soon after. It is now stored within a few seconds.
- *New from firmware files* takes a folder with Nokia's installers in it. The 6230, the 6600 and the 7610 are built from
  their package's unpacked files too.
- In the desktop app, *Rebuild and replace* says *Already up to date* where the image is already the one your files make.
  Before, it said that the image was built.
- The time left of a build is said once it can be known, and rather too long than too short. Before, it could go back
  from under a minute to two minutes.
- The *New phone instance* window closes as you press *Start*, where it stayed until the phone was made, and it keeps its
  words while it closes. If the phone can't be made, the window comes back and says why.
- A phone that can't start with the chosen camera says what to do, and a button does it.
- A phone that failed no longer shows "100 %" beside "Stopped", and the time shown when a run ends is the phone's last.
- The line "Loading the Nokia …" names the phone you opened. It said 6600 for the 7610.
- On a phone's screen, a phone no longer starts under the menu left open by the one before.
- While *Keyboard* in a phone's settings is open, the phone's keys show the computer's keys that press them.
- Digits, `*`, `#` and `+` go to a phone as your keyboard's layout types them, so a French or German keyboard dials as
  an American one does; `+` works in a number. On phones that read one key at a time, a digit pressed before the last
  one is up is no longer lost.
- A letter no longer presses a phone's key. A word typed by mistake could open the menu, call or switch the phone off.
  Menu, Edit, voice and the like are Alt with a letter now, and F3 calls and F4 ends. The number block's plus and minus
  press neither.
- F10 and your keyboard's Menu key press a phone's Menu key, where it has one. Alt with an arrow presses the arrow.
- While a phone has the keyboard, F5 and F7 do nothing, so a miss beside F4 or F6 no longer loads the page again. The
  browser's own button still does.
- A key map you changed keeps your lines and takes all others from the new built-in map. The earlier file stays beside
  it.
- On the 7610 and the 6600, Shift with an arrow marks text, Shift+F1 copies it and Shift+F2 inserts it.
- With *Sound buffer* on, as it is in the browser at first, the other side in a call is heard about 0.3 s late. It could
  be a second and a half. On a slow computer a call stops less often, also as it ends. The tone of a key you press in a
  call comes at once.
- Texts go out and come in during a call.
- A call that comes while the phone is still receiving a message of several parts shows at once. It could take up to half
  a minute.
- A phone that stood still for a minute or more, because you paused it, the computer slept or the browser stopped its
  page, gets the time from the network again, with its next call or text or once you leave it alone for a while. It
  stayed behind until its next start.
- A text for which the phone has no room is kept and sent again once there is room.
- A call ended while it is still being set up leaves the display. "Calling" could stay there.
- On Windows the desktop app could stand still after Alt or F10 until Escape or a click. It goes on now.
- A 6230, 7610 or 6600 stood still for good when the browser ended a part of it that runs on a second processor core. It
  starts again by itself now, with its memory as last saved, and says so.
- After some use, the 7250i could stop at every start. It now restarts by itself, as a real one does.
- The status bar shows less: the lights, the machine's time and its steps are now in the menu's Status section only.
- The bar under the phone and the *View* menu are the same for every phone. *Immersive view* is called *Full screen*
  now.
- One arrow in the corner hides the bar and brings it back: on a phone always, on a computer in full screen.
- The signs in the bar stand evenly on every phone and in every window. Nothing else in it moves when the speed changes
  or when the phone takes the camera or the microphone.
- The vibration and the sound are no longer in the bar. *Status* in the menu shows both, and says when the sound is off.
- The speed in the bar is the average of the last four seconds. *Status* in the menu has the last second's.
- What you press right after *Start* reaches the phone. In the browser it was lost until the phone's image was read.
- When a snapshot can't be continued, the window says that the phone itself is still there, with its memory as last
  saved.
- The 7610's power key is where the phone has it.
- The Nokia 7610 is found as a smartphone over Bluetooth, as its own software says.
- On an iPhone, the card that explains *Add to Home Screen* is shown in Chrome and Firefox too, and says what it is good
  for.
- On a small phone screen a phone is drawn as large as it fits. Some stood there at half that size before.
- When you change a phone's size, everything of it moves together.
- Two fingers move a phone as well as size it. When they lift, the phone goes to its size in one movement. Drawn
  together from a larger size, they bring it back to *Fit* and no further; a smaller size takes another pinch.
- When the browser closes the page while a phone runs, as an iPhone short of memory does, the phone starts again by
  itself once the page is back, with its memory as last saved. The bar says so for a moment. If it happens again within
  ten minutes, *All phones* offers the phone as before.
- With *Allow direct connections* on at app.ngfxe.com, up to eight phones behind one address, as in a school, are online
  at once. It was two. When the site has no place left, a page whose device sleeps gives its own to the phone that
  wants it.
- *Configuration* no longer has the list *About LLE*. What it said about sound is in the guide, under *Captured sounds*.

## 0.4.9 — 2026-12-29

- *Restore* in a running phone's *Snapshots* asks before the phone starts again: what it has saved since the snapshot is
  lost.
- *Phone content* shows a picture message of the 7610 and the 6600 with its words and its picture. It was listed as data.
  (#3, #77)
- A message without text in a conversation can also be settings that the network sent, and says so.
- A multimedia message that a save left out no longer gets the tick of a saved one, and the notice of files not saved
  goes once they are.
- Loading a snapshot of an earlier run asks whether the phone starts again from it. It was refused before.
- The message that a snapshot was not loaded goes when that phone stops, or once another snapshot loads.
- In the browser, a phone keeps its memory, SIM card and clock together when its page is closed just as it starts from a
  snapshot and is opened again within a minute.
- In Firefox on a computer with four or more processor cores, the 6230, the 7610 and the 6600 use a second one, as in
  Chrome and Edge. The 6230 comes closer to real time in a call, but can still fall behind for a whole one.
- After you add an app to the 6600's memory card, *Phone content* says that Bluetooth installs it better, and what to do
  when the menu shows a number instead of the app's name.
- *Fast start*, in Configuration under Look and feel, makes every phone start as fast as your computer can. Its sounds
  keep their normal speed. It is off until you switch it on.
- A sound that begins quietly is heard in one piece. The start-up tunes of the 6600 and the 7610 could stop after their
  first tenth of a second, for a second and a half.
- Nokia 8310: a page of many short lines or links, such as acme.com, no longer stops the phone when pages are converted,
  and the Nokia 3100 no longer drops a page of several hundred short lines without a word.
- *← Home* is now *← All phones*, in the bar of a running phone too, so you see where to choose another phone. A narrow
  bar shows a grid icon there instead of a bare arrow.

## 0.4.8 — 2026-12-28

- The desktop app and the command line list and download the ready-made flash images of the Nokia 6230, the Nokia 7610
  and the Nokia 6600. In 0.4.7 they left these three out, and only the web app had them.

## 0.4.7 — 2026-12-28

Four more phones, the Nokia 1100, the Nokia 6230, the Nokia 7610 and the Nokia 6600, in the web app, the desktop app and
on the command line. Each has a skin of its own, and ngfxe builds the flash image of each from Nokia's package.

- The Nokia 1100 (RH-18) runs its firmware 08.11: calls, text messages with predictive text, the torch, the alarm,
  Snake II. It has no browser, multimedia messages or Java, and the apps show it only what it can use. (#17)
- The 1100's torch, the white light on its top edge, lights from its Extras menu, from C at the idle screen and from a
  call's options.
- The 1100's ringing tones play on a small buzzer, as the 8310's do.
- The 1100's black-and-white screen is yellow-green when lit and grey-green when not, with the same fine grid between
  its dots, their soft shadow and the grain of the glass as the 2300's.
- The 1100 has no soft keys: the Menu key under its display confirms, and C goes back. The computer's keys for the soft
  keys and the call keys press these two.
- Gammu identifies the 1100 over the cable, and gnokii writes and reads its phonebook.
- *Phone content* reads the 1100's own contacts. Its firmware gives a PC nothing of its calls, messages and calendar.
- The Nokia 6230 (RH-12) runs its firmware 05.50: calls, text and multimedia messages, the browser over GPRS, e-mail,
  Java apps over the cable and over the air, its camera with video clips, the FM radio, the music player and the voice
  recorder. It is the first phone here on Nokia's TIKU chip.
- The Nokia 7610 (RH-51) runs its firmware 4.0421.4 and the Nokia 6600 (NHL-10) its firmware 5.53.0: calls, text and
  multimedia messages, the browser over GPRS, e-mail, Java and Symbian apps, the camera with video clips and the voice
  recorder. They are the first Symbian phones here, on Nokia's WD2 chip.
- These three have a memory card. *Memory card…* puts in an empty one, one with files of yours or the image of a real
  card, and *Save card image* gives it back as an image that a card reader writes to a real one.
- They have Bluetooth. A phone finds a computer, *ngfxe PC*, which takes files from it and sends it yours, and a
  headset, *ngfxe Headset*, for calls. It finds no other device.
- A USB cable goes into the 7610. *Install content…* puts files and apps on the phone over it.
- *Phone content* has their files, those on the memory card too, and their contacts, messages, calendar and calls.
- *Export all content…* of the 7610 and the 6600 has the phone's file system too: every file of C:, E: and Z:, in a
  folder for each drive. Untick *File system* to leave it out.
- Their own Synchronisation programs keep contacts, calendar and to-dos the same on the phone and in the window
  *Synchronisation…*, inside ngfxe. The 7610 does it over its USB cable or Bluetooth too, and the 6230 over its USB
  cable, as with a PC.
- They take their time and date from the network, so a new one doesn't ask for them. One made earlier keeps its setting:
  switch it on in the phone's menu. On the 6230 it is Settings › Time and date settings › Auto-update of date & time, on
  the 7610 Settings › Date and time › Auto time update, and on the 6600 the same under Tools › Settings. The 7610 and
  the 6600 restart for it.
- They need a faster computer than the other phones. In the desktop app, and in Chrome and Edge, they use two processor
  cores on a computer that has four or more. In Safari on a Mac only the 6230 does. In Firefox and in every browser on
  an iPhone or iPad they use one. With one core they can fall behind real time, for example while they ring. In Firefox
  the 6230 can do so for a whole call, and its sound breaks off.
- Building the flash image of one of the three from Nokia's package takes a few minutes, as the phone's first start is
  run for it.
- The Gallery of the 7610 and the 6600 sends pictures to a place inside ngfxe that reaches nobody else, with *Image
  uploader* in its options. They come to the card beside the phone, where you save them. Type the address
  `http://pictures.operator` on the phone first, with any user name and password.
- On the command line, `--pictures-out DIR` saves them as files.

### Every phone

- Keep a finger on the navigation key or the joystick and slide up, down, left or right: the phone follows without your
  lifting it. The mouse does the same with its button down. It works on every phone whose navigation key has four
  directions. *Navigation key* in Configuration switches it off. (#77)
- A notice about the camera, the microphone or the compass no longer moves the phone while you press its keys. The first
  two can be closed.
- *Phone content* reads the 2300's own contacts, where every list ended with "The phone didn't answer".
- The 1100, the 1600 and the 2300 give a PC their contacts and none of their other lists. *Phone content* and an export
  now offer just the contacts there. Before, the 1600's calls and calendar showed as empty, and *Messages* on the 2300
  ended after 20 seconds with "The phone didn't answer".
- *Export all content…* says so when a phone gives a computer no contacts from its SIM card, as the 1100, the 1600 and
  the 2300. Before, it said that the card could not be read.
- *Export all content…* names each list of the phone that could not be read, at its end and in the zip file's README.
  Before, the README could say that the phone has none.
- *New folder…* in *Phone content* makes a folder in the Gallery of a running phone, and *Delete…* beside a folder of
  your own deletes it with all there is in it. It works on the 3100, 3220, 5140, 6020, 6220, 6610i and 7250i.
- Opening the 1600's contacts in *Phone content*, or exporting them, could restart the phone. ngfxe now reads them from
  the phone's memory. A PC program that asks a 1600 for them over the cable can still restart it.
- *Phone content* showed a to-do without a day as due on 1 January 2002 on the 5140, the 6610i, the 7250i and the 6220
  with firmware 04.08. It now shows it without a day.
- Now and then an answer of the phone over the cable was lost, and *Phone content* said "The phone didn't answer".
- *Start again* works after the emulator has failed; the page no longer has to be loaded anew.
- Very rarely, a phone could stop for good while starting or reading its SIM card. It no longer does.
- A phone could switch itself off by chance, for example while a PC tool wrote a file to it. It no longer does.
- When a phone's software fails, the notice offers to start the phone again from some seconds before. ngfxe keeps the
  newest two of these moments. Before, each failure left one more file of some megabytes in the phone's folder.
- When a part of ngfxe's page fails, a card says so and leads you to *Home*, or loads the page again. A running phone
  goes on meanwhile. Before, the whole page went empty.
- When ngfxe refuses a start, for example from a snapshot another version made, the phone's next *Start* works at once.
  Before, it did nothing for a minute.
- A photo or another file the phone saved just before *Stop* is kept whole. Before, its end could be missing: in the web
  app, and in the desktop app on a slow computer.
- When a running phone can't be saved any more, for example because the browser's storage is full, the status bar says
  "Not saved" and *Stop* offers to save a snapshot first. Before, *Stop* said that everything saved is kept.
- A slider moved just before *Stop* is kept.
- Desktop app: something plugged in or changed on a new phone's first run was lost when the phone was started again
  right after the stop.
- A battery that runs empty switches the phone off. Before, most phones stayed on at 0 percent.
- When a phone stays dark because its battery is empty, the app says so and offers to plug the charger in. Once it
  charges, the app says that too, until the phone shows its first picture.
- A phone that is switched off with an almost empty battery charges when its charger is plugged in, and shows the moving
  battery meanwhile. The 2300, 3100, 3220, 5140, 6020, 6220 and 7250i showed a blank screen instead and stayed empty.
- A new 8310, 2300 or 1600 takes its date and time from the network too: its Auto-update of date & time is On. A phone
  you already have keeps its setting.
- 2300 and 1600: when an alarm rings on the switched-off phone and you answer *Yes* to "Switch the phone on?", the phone
  switches on and keeps its clock. Before, it reset there. The same goes for the power key while the phone is switched
  off and charging.
- The Nokia 1600 builds from its loose files too, not only from Nokia's installer. It needs one file more than the other
  phones, the NAI file, which holds its main menu; where it is missing, the app names it before you can press *Build*.
  (#114)
- A 1600 built from the installer of a version ngfxe has not tested has its main menu now. One you built before was made
  without it: build it again. (#114)
- Every retail variant of the Nokia 3100 builds from loose files, where only the tested one did. An operator's variant
  still needs the installer.
- The computer's T key presses the 5140's push-to-talk key, and Delete the C key of the phones that have one.
- The computer's keys press the phone's keys again once you have closed the phone's menu with *Hide menu*, a menu of the
  top bar, or a window opened from it. Before, they did nothing until you clicked the phone.
- On a narrow screen the menu closes once a call, a message, an app or settings are sent, so that the phone is in view.
- Home and a phone model's page, scrolled to their end, could jump for a moment as you came back to ngfxe's tab or
  window, so that a click meant for *Start* landed beside it or on *Import phone instance…*. They no longer do.
- Two quick taps on different keys both reach the phone, one after the other.
- The 3220's middle key lights its edge while it is held.
- The operator's internet and multimedia settings arrive once, when a phone first starts, and no longer at every start.
  *Send all settings* in the *Phone* menu sends them again.
- Web pages and downloads come faster. On most phones a larger download also uses several of the network's channels at
  once: a Java app of 57 KB is on the 6220 in 11 seconds instead of 66.
- With page conversion on, a phone can download tones, sounds, videos, themes, contact cards and calendar entries. It
  got an error for each of them before. A file that is too large for the phone now ends in a page that says so.
- When a phone runs slower than real time, its menus move more smoothly and its keys are answered sooner. Since 0.4.6
  such a phone showed far fewer pictures.
- If the phone had fallen behind real time before a sound began, the sound was heard up to 1.5 seconds later than *Sound
  buffer* says. It now keeps to it.
- The first multimedia message after a phone was switched off and on, or stopped and started, never came on the 3100,
  5140, 6220, 6610i and 7250i. It comes now. On the 6220 and the 7250i, one sent in the first minute after the phone was
  switched on could be lost as well. Such a message now comes about a minute later.
- A multimedia message gets the delivery report the phone asks for, one from each number it went to. *Phone content*
  lists a report the phone keeps as "Delivery report: delivered".
- *Incoming multimedia message…* takes a sound or a video beside the picture and the text, and *Sent multimedia messages*
  saves and sends back the sounds and videos of the messages the phone sent.
- When the phone refuses a multimedia message, ngfxe says so, with the message's size. Some phones say nothing
  themselves when one is too large for them.
- The browsers of the 6220, 3220, 5140 and 6020 open an `https://` address themselves, with the phone's own encryption,
  if *Allow direct connections* is on. Most of today's sites refuse encryption that old. An address typed with `http://`
  goes through the operator as before, which fetches the secure page itself.
- In the desktop app, a flash image that is a read-only file can be exported, a phone instance's folder with read-only
  files in it can be brought in, and an instance with such files can be duplicated. All three ended with an error.
- The phone's SIM card checks its codes. The phone can ask for the PIN when it starts, PIN and PIN2 can be changed, and
  fixed dialling works where the phone's menus have it. The SIM card's row in *Configuration* says which PIN and PIN2 a
  card starts with. A phone you already have gets this at its next start, and the contacts and messages on its card
  stay.
- The network offers its call services: a second caller waits during a call, calls can be diverted to a voice mailbox or
  barred, a text message gets the delivery report the phone asks for, and service codes such as `*100#` are answered.
- *Incoming call…* works during a call, and the item that ends a call from the other side names the caller, such as
  *+15550123 hangs up*.
- A text message no longer comes twice when you make a call or send a text while it is arriving.
- A phone set to send its text messages over GPRS and to stay connected sends them within seconds. Before, a message
  could wait almost a minute first.
- When a phone restarted just as a text message was being delivered, no call and no message reached it any more. They
  now do, and that message comes again.
- *Incoming call…* right after a multimedia message could come to nothing, without a word. The network now tries to reach
  the phone for 15 seconds instead of 4, and ngfxe says so if a call didn't reach it.
- *Incoming text message…* is now *Incoming message…*, as it sends more than text messages. A text message is still the
  first of its kinds.
- *Incoming message…* also sends a service message: a page's address with a text, which the phone shows and whose
  page it opens when asked, or a page it opens by itself if its settings allow it.
- *Incoming message…* also sends a cell broadcast: a text on a topic for every phone in the cell. The phone shows it
  once its own menu has the topic turned on.
- *Incoming message…* also sends the special texts a phone takes for what they hold: a business card, a calendar
  entry, a ringtone, an operator's or a caller group's logo, a picture message, a bookmark. A picture is drawn in
  black and white as you choose it.
- *Incoming message…* also sends a flash message, a text the phone shows as soon as it comes.
- *Incoming message…* also sends a position request: somebody asks the network where the phone is. The phone shows
  who asks, you accept or refuse on the phone, and ngfxe says what the phone answered. No position is measured or given.
  The 3220, 5140, 6020 and the 6220 with firmware 04.08 take such a request.
- The 6220, the 5140, the 3220 and the 6020 read and send e-mail with their own E-mail program, from a mailbox inside
  ngfxe that reaches nobody else and is kept with the phone. *Incoming e-mail…* and *Sent e-mail* are under *Network*.
- The 5140, the 3220 and the 6020 take that mailbox from the operator's settings. The 6220's is typed in on the phone,
  and *Incoming e-mail…* shows what to type. On the 3220 and the 6020, E-mail opens for the first time only with an
  earlier date set in the phone: the *Quick guide* has the steps.
- The 6020's first firmware, 03.52, takes the operator's settings, so its browser, multimedia messages and Java apps
  from the web work. Before, it filed the settings as an unknown file.
- The 6220, 6610i, 7250i, 5140, 3220 and 6020 synchronise their contacts, calendar and to-dos with their own
  Synchronisation program, which uses SyncML. *Synchronisation…*, under *Network*, holds the other side, inside ngfxe,
  which reaches nobody else: add contact and calendar files there, synchronise on the phone, and save everything as
  files.
- The same window synchronises the 3220 and the 6020 over their cable, and the 6220, the 5140 and a 6020 with firmware
  03.52 by infrared, as a PC does. That needs no settings in the phone.
- The 6220 with firmware 04.08 has no synchronisation in ngfxe: switched off in the middle of one, its own software may
  not synchronise its contacts again until they are all deleted. The same goes for any other version of the 6220 but
  06.34. The window says so.
- One of these phones that is switched off in the middle of a synchronisation forgets which of its contacts were new,
  changed or deleted. A new or changed one comes to ngfxe once it is changed on the phone again. One deleted on the
  phone stays in ngfxe, and does not go back to the phone by itself.
- On the command line, `ngfxe irda gateway --modem PORT` gives a PC program the modem of a phone with infrared, so that
  the PC gets on the internet through the phone. The guide has the steps.
- On the command line, `--port-in STEP:FROM:PORT:TEXT` sends a text to a Java program that waits for one (at
  `sms://:PORT`), `--flash-in STEP:FROM:TEXT` a flash text, which the phone shows as it comes, and
  `--position-in STEP:NOTICE:FROM` a position request.
- *Night mode* in the Camera of the 6220, 6610i, 7250i, 3220, 5140 and 6020 makes a dark scene brighter, with a slower
  viewfinder. Before, it changed nothing. On the 5140 only the viewfinder gets brighter: its software takes the photo as
  by day.
- *Image quality* in the same phones' Camera counts. Normal, which the phones start with, is now coarser than High and
  takes less of the phone's memory, as the menu promises, and Basic more so. High is what every photo was before.
- The same phones' photos keep colour at the full height, as photos of a real 5140 do. Colour edges are a little finer
  and a photo is about a tenth larger.
- The 5140 no longer restarts when its *Image sequence* takes a very noisy picture, as a webcam in a dark room makes.
- *Picture file*, for the phone's camera, takes a JPEG too, turned the way the photo was taken.
- A headset that names itself, or a loopset, left in the phone no longer starts voice dialling by itself on the 6220,
  the 5140, the 3220 and the 6020.
- The radio of the 6220, 6610i, 7250i and 5140 plays two of its five stations in stereo with a headset that names itself
  to the phone. With the basic headset it stays mono, as before.
- The radio of the same four phones is heard through the phone's own loudspeaker too: *Options*, then *Loudspeaker*, in
  the radio. Before, it was silent there. The volume keys change how loud it is.
- The volume keys change how loud their radio is with a headset too. On the 6220, 6610i and 7250i it starts quieter
  there than before: four presses up, it is as loud as it was.
- *Headset button* also presses the button of a headset that names itself, of a loopset and of a music stand.
- The phone notices at once when an accessory that names itself, such as a car kit, is pulled out. Before, it noticed at
  its next key press.
- Choosing another accessory for the Pop-Port while one is in it works. The phone kept showing the first one before.
- The desktop app brings the sound back by itself when the computer's sound output goes away, stops or changes, and the
  phone runs on meanwhile. While there is no output, the status bar says "No sound output on this computer".
- Desktop app: on a slow computer the phone's camera said "CAMERA BLOCKED" while Windows was still opening the
  computer's camera. It now waits until Windows has answered.
- The web app gives a slow sound output up to five seconds to start. Before, it started it again after less than half a
  second, which could begin the wait anew each time. When you come back to the page, it checks that the sound keeps
  playing, and tells you if it stops.
- In Firefox on Linux, the page no longer freezes now and then when a phone starts.
- On phones and tablets, the back camera is used unless you choose another one.
- On an iPhone, the phone's sound could stay quieter after the phone had used the microphone. Once the microphone is
  closed, ngfxe now tells the browser that it only plays sound, so that the loudness comes back.
- A snapshot taken the first time a phone ran still starts and exports after its flash image was updated, rebuilt or
  deleted. Before, ngfxe said that the image was no longer there. If there is no room to keep the old image, the update
  stops, changes nothing and says what to do.
- A snapshot made with 0.4.0 to 0.4.6 usually can't be continued in 0.4.7. ngfxe then says so and can make a new phone
  from it: its memory is as it was that day, its SIM card as it is now. The phones themselves are kept, with their
  contacts and messages, and start as usual. The snapshots 0.4.6 took of a 6220 or 6610i in HLE mode do go on, with
  *Start from it* or *Restore*.
- *Start from it* always starts the snapshot. With a phone last run by another version of ngfxe, it could start the
  phone's own memory instead, without a word.
- A snapshot taken while a 6220 or 6610i had its other DSP setting can't be loaded into the running phone. ngfxe now
  says which setting it needs, and offers a new phone from the snapshot's memory. Before, it named only options of the
  command line.
- A phone goes on from its snapshot after you have changed a setting under *Network and internet*, all but *Emulate
  operator network*. What you switched off stays off. Before, ngfxe said that an older version had made the snapshot.
- When a snapshot can't be continued because the phone's network, SIM card, battery or camera is set differently now,
  ngfxe names the setting and offers to make a phone from the snapshot. Before, it showed a long technical report.
- A web page that was still loading when you stopped a phone or loaded a snapshot could show up later in place of the
  page you opened next. That no longer happens. An app that had a connection open in the snapshot now learns at once
  that it is gone. Before, it could wait up to a minute.
- All snapshots of a phone start in its duplicate too. Before, those taken in the phone's second session or later
  didn't.
- A phone made from your own firmware file: a snapshot taken the first time it ran still starts after the phone has run
  again.
- At a few widths of the window a phone's page was empty, for example the 6020's and the 2300's on a screen 1600 pixels
  wide with its scaling at 150 %. The page now stays at every width.
- *Export phone instance…* saves nothing when a part of the phone can't be read, and says which part and why. Before, it
  saved the phone without that part.
- Web app: ngfxe pages opened at the same moment, as when the browser restores its tabs, all show your phones. Before,
  one could open without them until it was loaded again.
- Web app: a phone that is open in another tab can't be deleted or reset. ngfxe names the phone and says what to do.
- Web app: in Safari, starting a phone failed at once while another tab still had its files open, for example a tab that
  was just closing. The start now waits for that tab, as in other browsers.
- Web app: a tab writes nothing more into a phone you have taken over in another tab.
- Web app: where the browser's storage doesn't let ngfxe read a phone's newest changes, *Export* and *Duplicate* end
  with an error that names the file. Before, they left the changes out without a word.
- Web app: where the browser's storage stopped answering for one of a phone's files, everything asked for after it
  waited until the page was loaded anew. It now waits 35 seconds at most.
- Web app: when the browser closes the page by itself while a phone runs, as browsers on phones do when they need the
  memory, Home says so when you come back, and a button starts that phone again.
- Web app: coming back to ngfxe with the browser's Back button could show "The emulator failed" until the page had
  loaded again. It now shows the start.
- Web app: Chrome deletes a site's files when the disk is full or when you clear the site's data. If that happened while
  a phone ran, *Stop* hung, and so did taking the phone over in another tab. Both work now. The phone itself is not kept
  then, but while it still runs, *Export phone instance…* saves it as it is at that moment, without its snapshots,
  screenshots and captured sounds.
- Web app: on a network that takes a request and never answers it, the page stood at "Starting the emulator…". It now
  starts after 4 seconds, or after 15 the first time.
- Web app: on an iPhone the browser's loading bar could stay over a page that was all there, after Back or in a tab that
  was opened again. It now goes away.
- Web app: closing the page at the very moment a phone was stopped could mix two saved states of its memory. It no
  longer does.
- Web app: in a private window of some browsers, leaving the page while a phone ran could keep ngfxe from opening again:
  it stood at its start without a word. ngfxe now uses the browser's storage in a way that avoids this. If the storage
  still gives no answer for 15 seconds, ngfxe says so: "The browser's storage doesn't answer. Close this tab, then open
  ngfxe in a new one."
- Web app: when the browser has no room for the zip file of an export, ngfxe says so and what to leave out.
- Web app: saving or exporting a lot of files takes much less of the browser's memory.
- Web app: in a private window of Safari, calls with the microphone still use more and more of the browser's memory, but
  less than before.
- Web app: a snapshot saved while the phone is still starting keeps the name you gave it.
- Desktop app: starting ngfxe twice brings the open window to the front instead of opening a second one on the same
  phones.
- Saving a file the phone is still writing no longer waits up to 90 seconds for nothing.
- A PC tool that closes the cable's connection and opens it again at once is no longer refused as a second one.
- Landing page: less text, which also says how ngfxe works, and a button that says the desktop app is for Windows. A link
  to it shared in a chat shows a title, a description and a picture.
- ngfxe has a new icon, a plain Nokia 6220 in one colour.
- After a page was in the background, the browser sometimes needs a new output for the sound. The phone's sound now goes
  on at once there if the emulator kept up for the last ten seconds. Before, it stopped for as long as *Sound buffer*
  says, 1.5 seconds unless changed, and then played that much behind the picture.
- Web app: after a key in a call, the other side could stop for 1.5 seconds at the next pause in the speech. On the 6220
  this now happens a little less often if your computer keeps up.
- What a phone sends by infrared comes to ngfxe, which shows it beside the phone and offers to save it: a picture from
  the Gallery of the 6220, 5140 and 6020, a contact's business card from the 6610i, 7250i and 8310.
- The 8310 takes business cards by infrared, with *Install content…*.
- In a phone's *Actions*, the words under *Install content…* name only the kinds of files that phone takes. Before, they
  named music, video clips and recordings for every phone.
- A damaged skin file is refused. Before, it could stop the phone that was running.
- The new phone dialog shows all of a phone's settings also when its flash image is kept twice. Before, some were
  missing, and a new 8310 could start with page conversion off.
- *Send and receive files*, the former *Install queue*, says what to do on the phone when it is your turn, and why a
  file did not go. Phones without infrared or Bluetooth keep the old name. In a phone's browser the emulated phone keeps
  its size while it is open.
- *Send and receive files* is tidier: the file being sent is at the top, the others are under *Received from the phone*,
  *Not sent*, *Waiting* and *Done*, and files you add show in the list at once.
- With a headset in and *Use text phone* on in the phone's enhancement settings, an incoming call ended the emulator.
  The call now rings and can be answered.
- Calling by voice on the 8310 finds the names on the SIM card too. Before, it found only those in the phone's own
  memory. An 8310 you already have stays as it is; a new one has it.

## 0.4.6 — 2026-12-19

Three more phones, the Nokia 6020, the Nokia 1600 and the Nokia 2300, in the web app, the desktop app and on the
command line. Each has a skin of its own, the 6020's and the 1600's with two looks, and ngfxe builds the flash image
of each from Nokia's package.

- The Nokia 6020 (RM-30) runs its firmware 05.22 in the web app, the desktop app and on the command line, with its
  DSP's own code: calls, text and multimedia messages, the browser over GPRS, Java apps over the cable and over the
  air, its camera, infrared, and push-to-talk through the emulated operator. Phone content has its files, contacts,
  messages, calendar and calls. Its skin has two looks from Nokia's press photos, graphite grey and silver grey, and
  ngfxe builds its flash image from Nokia's package.
- The Nokia 1600 (RH-64) runs its firmware 07.02: calls, text messages with predictive text, the alarm, Snake Xenzia.
  It has no browser, multimedia messages or Java, and the apps show it only what it can use.
- The 1600's colour screen shows all of its 98 × 70 dots, as its firmware draws on them.
- The 1600's tones come from its main processor and play through its loudspeaker's amplifier, about as loud as the
  6610i's.
- The 1600's skin has Nokia's silver front, and *Silver, worn*: a used 1600 photographed by DYVER (CC BY-SA 4.0).
- The Nokia 2300 (RM-4) runs its firmware 08.11: calls, text messages with predictive text, the FM radio, the alarm,
  Snake II. It has no browser, multimedia messages or Java, and the apps show it only what it can use.
- The 2300's black-and-white screen looks as the real one does: a warm white when lit, grey-green when not, with the
  same fine grid between its dots, their soft shadow and the grain of the glass as the 8310's.
- The 2300's tones come from its main processor and play through its loudspeaker's amplifier, about as loud as the
  6610i's.
- The 2300 has no soft keys: its Navi key under the display confirms, and C goes back. The computer's keys for the soft
  keys and the call keys press these two.
- The 2300's skin is its white front, from Nokia's user guide for China.
- gnokii and Gammu identify the 2300 over the cable, and gnokii writes and reads its phonebook.

### Every phone

- A new phone takes its date and time from the network as it starts, as phones on a real network did (#7). In the
  apps it is your computer's clock and time zone. Its Auto-update of date & time is On, where Nokia left it Off; a
  phone you already have keeps its setting. A new 8310, 2300 or 1600 starts with it Off, as their memory is of an older
  kind that ngfxe's factory does not write: on these, switch Auto-update on in the phone's own menu.
- A replay log now holds when and in which time zone its session ran, so look at it before you attach it to a bug
  report. Text messages carry your time zone too.
- Every phone follows its own volume: the ringing volume and the profiles' (Outdoor rings louder, Meeting quieter),
  the keypad tones' level, and the call's volume keys. At the settings a phone comes with, its key tones, ringing tone
  and calls sound as before.
- Sounds with no volume setting of their own play as loud as the phone sets them against the others, so some sound
  louder or quieter than before at the default settings (in dB):

  | Phone | Start-up tune | Tone at a call's end | Other |
  | --- | --- | --- | --- |
  | 3100 | -6 | -6 | a Java game's sound -6; a Gallery tone -12; the alarm clock's tone and the tone after the PIN -16 |
  | 3220 | as before | -2 | the camera's shutter +8; a Gallery tone -10; the tone after the PIN -14 |
  | 5140 | +4 | +10 | the camera's shutter and a Gallery tone +4; the message tone -6 |
  | 6220 | -6 | -6 | the camera's shutter +4; a Gallery tone -12; the alarm clock's tone and the tones for the PIN and an accessory -16 |
  | 6610i | -10 | -10 | a Java game's sound -10; the camera's shutter +4; a Gallery tone -16; the alarm clock's tone and the tone after the PIN -20 |
  | 7250i | -10 | -10 | a Java game's sound -10; the camera's shutter +4; a Gallery tone -16 |
  | 8310 | -6 | +4 | the End, power, scroll and selection keys' tones and the ring-back tone +4; the power-on beep and the phone's notes -2 |

  The tone at a call's end follows the call's volume as well. Through a car kit or a loopset the phone's sounds play
  at the codes it uses there, 10 to 18 dB quieter than before on the 6220 and the 6610i.
- A service code that restarts the phone, such as `*#7220#` on the 6610i, no longer ends it when typed in its first
  30 seconds: the phone starts again from its memory. The guide lists what the service codes do on each phone (#4).
- The operator's settings reach a phone about 15 s after it registers on the network, where they were sent at
  once, and the service centre sends all it holds on one connection, as a real one does. On a phone just switched
  on, pages can open a few seconds later than before (up to 8 s on the 8310 and the 3100).
- A call no longer ends when the phone asks the network for a service it refuses during the call. The 1600 and the
  2300 ask for one about 35 s after they are switched on.
- The 8310 rests its processor at the idle screen like the other phones, so it costs the computer about a quarter as
  much while it waits.
- The 8310 finds weak cells: it registers down to -100 dBm, as its System Module gives, where it lost the network below
  -84 dBm.

### The apps

- Realistic LCD has a Strength, in the phone's Configuration under Look and feel: how strong the grid, the shadow and
  the grain of the 8310's screen are together, from 25 % to 200 %. 100 % is the look of 0.4.5. On a running phone the
  screen follows the slider as it moves.
- Buzzer sound: a change is heard at once, also in the middle of a tone. Before, it came up to two seconds later,
  depending on the web app's Sound buffer.
- Sound buffer offers Adaptive: the sound plays at once, in step with the picture, while the emulator keeps up. Its
  first slowdown is heard as a short gap and arms a 1.5 s cushion, let go again once the emulator keeps up. The
  defaults are as before.
- In the browser, a phone running its DSP's own code runs more smoothly: the code made for it is compiled beside the
  phone, where its first call held the phone up for about a third of a second, and what speeds up its next start is
  kept once a minute instead of every ten seconds, which cost up to a third of a second each time on the 8310.
- The skins' pictures have clean edges: no dotted light line round the pink and the dark grey 6220, no stairs or specks
  round the white 3220s, the 3220's NFC Shell has its clear top whole, and the red 5140 has no white dot beside its
  foot.
- On the 3220, 5140, 6220, 6610i and 7250i the display covers all of the screen on the photo, and no thin dark line
  shows between it and a light casing.
- The apps call the middle key of the 3220 and the 5140 the Middle selection key, as their user guides do, where they
  said *select*.
- Configuration: *Push-to-talk service* shows only on a phone with a push-to-talk key. Before, it stood on every phone,
  in the summary too ("no push-to-talk"). A phone's options file keeps what it says.
- Configuration: under *Convert pages to be viewable on the phone*, a line says that without *Enable internet* it
  applies to the operator's Sample of the web only, and with no operator network that it needs one.
- The keyboard editor no longer says "'select' is not a key of this phone" (or the same of the volume keys) for the
  built-in map's own lines. That map is for every phone, so a key one phone lacks is no slip. A line of your own for a
  key the phone lacks still gets its note.
- The built-in keyboard map's first lines say where it is kept, in two short lines: the desktop app's file on Windows,
  and a browser's own storage.
- The opt-in usage counts name every phone the apps run by model. Before, the 3100, 3220, 5140 and 8310 were counted as
  "other".
- A notice that stays until you close it no longer covers an open menu or popover (the Settings menu's Dark and Light,
  for one). It steps aside in one move, as the menu opens, and stays there as the menu closes.
- A notice over a phone's bar no longer catches a press on View or Menu: a press there is the bar's, and a notice at
  the foot of the stage fades in and out where it stands instead of sliding across the bar.
- A phone started straight from its flash image (`ngfxe-desktop IMAGE`) shows its model, hardware revision and firmware
  in Configuration, and offers only the DSP its firmware can run. Before, the 8310 and the 3100 were offered HLE there.
- A phone started straight from its flash image is named in the top bar as a new phone of it would be ("Nokia 8310 V
  06.20"), and a phone switched off says Off.
- Incoming text message: a text longer than 160 characters is no longer cut. The network sends it in parts, as real
  networks do, and the phone joins them: up to 6 parts on the 3100, 3220 and 5140, 4 on the 6220, 3 on the 6610i and
  7250i; the 8310 shows each part as its own message. The field counts the messages from the second on ("2 texts") and
  takes up to 6 (918 characters, 402 with a letter outside the GSM alphabet). Letters such as á or ї arrive as typed
  instead of as question marks.
- Incoming text message: *From* takes a number, or a name of up to 11 characters of the phones' alphabet (letters,
  digits, spaces and signs such as - & @), as a bank or an operator sends from. The phone shows the name. A character
  the alphabet can't carry, or a name over 11, is refused under the field, which says which. *Incoming call* takes a
  number only, and says so.
- A session now takes any number of incoming texts, calls and settings. Before, the 17th of a session was refused.
- *Send settings* answers in each phone's own words. On the 3220 it now says "Configuration sett. received", then Show
  and Save, as the phone does.
- *Switch on or off* switches a phone on with a press as long as its board needs (8 s on the 8310, 1.5 s at least), and
  switches a phone off also in the first seconds after it starts, once its start lets go of the key; until the phone is
  off, the app says "Switching off…". Before, there it only let the key up and *Switch off and stop* said the phone was
  stopped before it switched off.
- Home shows each phone instance in the look it last chose (the 3220 in its NFC Shell, say); the model's card keeps the
  model's own picture.
- The phone's menu panel keeps its head in place when a control far down is brought into view, by the keyboard or
  the pointer. Before, the whole panel moved up and its head left the window.
- A hardware revision that covers several HWIDs reads with a dash: HWID 0801–0802 on the 8310, HWID 2701–2704 on the
  3100.
- The 5140's push-to-talk help reads as steps: open Push to talk and choose Switch PTT on; in every group you join,
  the service plays back what you say and a test caller talks to you.
- A phone instance keeps the replays of its last three sessions, each with the flash image it started from compressed,
  and an older one only while a snapshot taken in it is kept: a phone started often no longer grows by a whole flash
  image a start (about 25 MB for a 6230).
- *Settings › Storage…* shows each opening's own figures: opened again, it counts afresh instead of showing the last
  ones.
- *Settings › Storage…* counts the offline files by their own size. The browser's figure for them could stay three
  times too high, even after *Clear all data…*.

### Phone content and the firmware studio

- An M4A file is AAC sound, listed with the music, not as a video.
- Firmware studio: a 6230 keeps its Gallery in a second memory, its NAND. Open its NOR and its NAND together, or a
  phone's folder that holds both, and they are read as one phone: the files, the deleted ones and Compare with… take
  both. The desktop app opens the NAND beside a NOR by itself. One opened alone says which file is missing.
- Firmware studio: of the 3220's and the 6230's Gallery a deleted file is listed by its name and size even where its
  bytes are gone.
- The firmware studio and the skin editor mark the chosen row in grey instead of blue, as the running phone's side
  menu does since 0.4.5: in the explorer and the structure, and in the lists beside them (the studio's files and
  records, the skin editor's findings).

### Product catalog and project

- The 8310's lead picture is made from a better copy of Nokia's press photo, so it looks cleaner.
- The assets' records are YAML files with schemas: the attributions, the skins' fit list, the built-in sounds, the
  test media and the device content's covers, where they were TSV, TOML and JSON.

## 0.4.5 — 2026-12-16

Two more phones, the Nokia 3100 and the Nokia 8310, in the web app, the desktop app and on the command line. Each has a
skin of its own, the 8310's with two looks, and ngfxe builds the flash image of each from Nokia's package.

- The Nokia 3100 (RH-19), sold as the 3120 too, runs its firmware 03.10 and 06.31: calls, text and multimedia messages,
  the browser, Java games, PC tools over the cable. Its camera and its FM radio were accessories for its Pop-Port, and
  ngfxe doesn't have them.
- The Nokia 8310 (NHM-7), contributed by djr-747 (#110), runs its firmware 06.20: calls, text messages, the browser over
  GPRS, the FM radio, infrared, voice dialling, its four games. Phone content has its contacts, messages, calendar,
  to-do list and calls, to look at, save and export. The apps show it only what it can use: no multimedia messages,
  Java apps or files to install.
- Pages from the web fit the 8310: a long page comes in parts the phone can hold, and pictures come in black and
  white, logos with clean edges. A new 8310 starts with page conversion on, as its browser reads only WAP pages.
- The 8310's black-and-white screen looks as the real one does: pale blue when lit, grey-green when not, with a fine
  grid between its dots, their soft shadow, the grain of the glass and the shade its frame casts on it. Realistic LCD in
  the phone's Configuration turns those four off.
- The 8310's ringing tones, message tones and game sounds play through a small buzzer, as on the real phone. Buzzer
  sound in the phone's Configuration makes them brighter (the default) or softer.
- The 6220, 6610i, 3220, 5140 and 7250i show their display's whole 130 × 130 glass (#5). The one-pixel border round the
  phone's 128 × 128 picture was cut off, so a soft key's word, such as Options in the Gallery, touched the edge. The
  border is white on the 6220, 6610i, 5140 and 7250i (on the 6220 with firmware 04.08 and on the 6610i it turns black
  once a photo is taken, and stays so), and each screen's background colour on the 3220. Screenshots have the border
  too. Phones you kept start as before, and snapshots saved by an earlier version keep restoring.
- No thin line of the page shows round the phone's display any more. It was easiest to see in light mode.
- By chance, a phone's cable could stay silent from its start on. The contacts, messages, calendar and calls in Phone
  content, Install content and PC tools then got no answer until the phone was started again. Fixed on every phone.
- The running phone's side menu marks the open section in grey instead of blue.
- The drawn phone has its + on the star key, as the real phones do, and no longer on 0.
- The blue 5140's picture has no white specks under its foot any more.
- The Skins page lists the built-in skins of the phones you can start. It showed the 6230's too, which the app doesn't
  offer yet.
- Desktop app: Incoming multimedia message… shows the picture you choose. It showed a broken image, though the phone got
  the picture.
- Product catalog: what you choose is marked in the same tint as in the apps, easier to see in dark mode.
- Skins: a light can bring a picture of the phone with that light on, which the apps fade in, and a cutout can lay the
  frame's shade on the display's glass. The 8310's skin has both. Earlier versions of ngfxe refuse a skin with either.
- Skin editor: a photo separated for print (a CMYK JPEG) shows in its true colours.
- `ngfxe-fw die lay` refuses a layout that would erase the phone's permanent memory. It laid a broken image before.
- Firmware tools and studio: the language packs of early phones such as the 8310, which Nokia enciphered as it did their
  main image, are read. `ngfxe-fw decrypt PACK --mcu MAIN.fls -o OUT` writes one in plaintext.

## 0.4.4 — 2026-12-14

- Credits in the app's top bars opens Credits and notices: who contributed, the people and projects ngfxe thanks (as
  the README names them), the music, each skin's pictures with their credit, licence or terms and source, and the
  software's notices; the desktop app's Show the files opens the folder they are in.
- Try other emulators is now Try other projects.
- The top bars' links are words alone, with no icons. Where a bar has no room for one, it moves into the Settings menu
  whole.
- Desktop app: Help has the GitHub row the web app's has; it opens in your browser.
- Dark mode: a chosen row, card or tab shows a stronger tint, easy to see on the dark ground.
- Home's vote card and Other projects: their links are words alone, without arrows.
- Product catalog: every DCT-4 product type has a picture, Nokia's own for 22 more of them, and a type that shows
  another type's pictures says whose they are. The PT-6 and the DTE-1 go by their names, the Nokia Remote Camera and
  the Nokia D211.
- Firmware studio: a phone's NOR read off its chip opens as the phone's flash image, with its files, records and die
  map, and `ngfxe-fw die unscramble` writes that image.
- The Nokia 8310 (NHM-7) is being brought up, contributed by djr-747 (#110): its hardware is modelled and the command
  line runs your own image of it; the apps don't offer it yet.
- `ngfxe run --replay` replays a kept phone's sessions. It refused them, because the phone's clock file had moved on
  since; a replay now starts the clock where its log says and leaves the file alone, and `--rtc` beside `--replay` is
  refused.
- Export phone instance… of a phone that was made but never started gives a zip that Import phone instance… takes: it
  carries the memory the phone would start with.
- A window narrowed to a phone's width while a dialog is open switches to the phone layout at once. Before, the top bar
  stayed cut at the window's edge until the dialog closed.
- Loading the same snapshot again into a running phone no longer repeats the keys pressed after it was taken.
- Personal data exported as tables: a cell that starts with any kind of space before a formula sign is saved as text,
  so a spreadsheet does not run it.
- The 3220: an unplanned reset stops a run, as on the other phones, and Rewind works.
- The 6220, the 3220 and the 5140 report the chip ids their own software lists for their silicon: 0x1131 on the 6220's
  first boards (UPP8M v3.01B2), 0x1130 on its later boards and on the 3220 and the 5140 (UPP8M v3.5). The two were
  swapped. Phones you kept start as before, and snapshots of these three phones saved by an earlier version keep
  restoring: the phone answers the id it was saved with until it is next started afresh. A replay log an earlier
  version recorded from power-on plays back with the corrected id, and may end elsewhere than its session did.

## 0.4.3 — 2026-12-11

- Try other emulators: a button in the app's top bars, in Help and in the command palette opens a short list of other
  people's emulators, starting with the DCT-3 emulator by djr-747, with its site and its source.
- Landing page: the main button says which phone it opens, Try Nokia 6220 now. Under the buttons, one quiet line says
  who made ngfxe and links the vote for the next phone and the roadmap, which leave the top bar, and another points to
  the DCT-3 emulator.
- Desktop app, portable copy: Storage no longer counts the window's own browser files, and Clear all data no longer
  tries to delete them while the app runs. Kept in names the data folder once.
- Desktop app: the configuration says the choices for every phone are kept on this computer, not in this browser.

## 0.4.2 — 2026-12-10

- Vote for the next phone and see the roadmap: Vote and Roadmap in the landing page's top bar, Vote for the next phone
  and Roadmap in the app's Help, and a card with both on the app's Home, which can be closed. Each opens in a new tab,
  from the desktop app in your browser.
- Desktop app: the sounds a running phone makes are listed under Captured sounds, to play and save.
- Desktop app: Save… for a captured sound, and Export outlines as SVG… in the skin editor, ask where in the system's
  save dialog, the Downloads folder first, and say where the file went.

## 0.4.1 — 2026-12-09

- Web app: a phone that was restarted, restored from a snapshot or started right after another was stopped could,
  in its first seconds, run a piece of translated code made for the phone before it, and then stop or misbehave.
  Each phone's translated code is now kept apart.

## 0.4.0 — 2026-12-09

Your phone's files, contacts and messages can be looked at and taken off it, PC tools work on ngfxe.com too, and the
firmware studio opens a phone's flash image.

### Phone content

- *Phone content*, beside a running phone and in a phone's menu on Home, shows what a phone holds: its photos and videos,
  pictures, tones and recordings, music, apps, themes and every other file. Pictures are shown, animated GIFs and
  wireless bitmaps among them, and the files you choose are saved. It works for the five shipped phones, running or not.
- A running phone's contacts, messages, calendar and calls are there too, read over its cable with nothing on the phone
  changed. A stopped phone has its multimedia messages.
- *Add files…* sends files to a running phone, each to where the phone keeps its kind, or into the folder of the Gallery
  that is open. *Delete…* deletes files from the Gallery. On the 6220, the 6610i and the 7250i it deletes Java apps too,
  with what they saved.
- Java apps and games are listed by their own names and icons.
- The lists can be searched and sorted. *Show pre-built content* leaves out what came with the phone, in every list and in
  the numbers beside the kinds.
- *Export all content…* takes it all at once, in open formats with a README: a zip in the browser, a folder or a zip in the
  desktop app.
- `ngfxe files list`, `save` and `export` do the same from a flash image or a phone instance, with no phone running.
- The desktop app lets a phone finish writing its newest file before it stops, and `ngfxe run --install` ends only once
  the phone's flash is quiet.
- Export phone instance… can leave out the snapshots, replays, screenshots, captured sounds and sent multimedia messages. It
  no longer holds the last session's log or paths of your computer. An imported phone opens no port for PC tools until you
  turn one on, and asks before it uses your camera or microphone.

### Firmware studio

- A phone's flash image opens to the phone's files: the Gallery, tones, messages and Java apps, the 3220's Gallery too.
  Pictures are shown, and any file opens as hex.
- Save… saves one file, and Save all… puts them all in one zip, with or without what came with the phone.
- The files deleted on the phone and still in its memory are listed too, each to look at and save by itself. Older copies
  shows what is left of a file's earlier versions. The 3220's deleted files are not listed yet.
- Records lists what the phone's permanent memory holds, with what is known of each record. The hex view says what the
  bytes belong to.
- Compare with… holds two flash images against each other: the files and records added, removed and changed, and their
  bytes side by side.
- A file shows and exports whole. Nothing is masked any more, so there is nothing to reveal; a small label marks a phone's
  own data.
- A 6230's files are not read yet.

### Flash images and the firmware tools

- Export flash image, in a snapshot's ⋯ menu, saves the phone's memory as it was when the snapshot was taken. On the
  command line it is `ngfxe snapshot media`.
- `ngfxe-fw fs list`, `extract` and `compare` read the 3220's Gallery too, and `fs list --json` has each file as
  `ngfxe files list --json` prints it.

### PC tools

- PC tools such as Gammu and gnokii work with a phone on app.ngfxe.com, through `ngfxe bridge` on your computer. Links are
  off until you turn one on, and the page looks for the bridge only then. Safari does not let a site do this.
- A link is turned on, moved and turned off while the phone runs. PC tools says what it is doing, offers a free port when
  one is taken, and has the tools' settings to copy.
- Security: while a link was on, a web page open in your browser could send commands to the phone through the link's
  port. Connections from a browser are now closed at once.
- Nokia PC Suite 5.62 connects over the cable to the 6220, 6610i, 7250i and 3220, from a Windows XP virtual machine. It
  does not connect to the 5140.
- `ngfxe irda gateway` lets PC tools use the phone's infrared, and `ngfxe fbus reset` makes a phone ready for the next
  tool.
- Files come over the cable without the phone sending them twice, and a slow tool is waited for.
- When a tool's request makes the firmware reset the phone, the app starts it again and says so.
- A replay made in 0.3.1 or before, in which Nokia PC Suite opened the cable, runs differently from there on.

### App

- A phone keeps its SIM card between starts, with the texts and contacts on it. Reset puts a new one in. A card's file
  that cannot be read is kept, never overwritten.
- An install that waits for infrared no longer holds up the ones that go over the cable.
- A phone always starts with its menu at Actions, not at the section last used.
- The Windows download has the command line too, `ngfxe.exe`.
- Ready-made images on ngfxe.com download straight from files.ngfxe.com.

### Project

- GitHub has a form for problem reports, and a page on [getting help](.github/SUPPORT.md).
- The Nokia 6230 is being worked on: in a developer build it calls and sends texts on the emulated network. ngfxe.com and
  the Windows download do not offer it yet.

## 0.3.1 — 2026-12-06

The skin editor is on for everyone, the apps fit narrow windows and fingers better, the browser's storage keeps its
files when it is full, and the emulated network has a name of its own.

### Skins

- The skin editor is in the web and desktop apps with no flag to set, and the Skins page is now the Skin editor, on
  Home's bar. The flag `skins.editor` now only turns it off.
- New skin… makes a skin from a photo of a phone's front, or from the generic phone drawn in colours.
- The Skin editor's pages fit a phone's width and a finger.

### App

- A running phone's bar starts with ← Home, which replaces the Stop button. Why a stop is asked stays above the
  choices.
- A quick guide opens from Help, the bar's Guide and the command palette.
- The Pop-Port is one choice, in Configuration and in Actions. The headset button is greyed while no basic headset is
  fitted.
- The install queue and the restart card stand beside the phone, never over its keys or screen. An install's Send by
  is chosen before it is sent, and the phone keeps the choice.
- Every toast has a close button. A warning's toast goes when its problem clears, and Recent notices keeps it.
- Keep captured sounds, in Configuration › Sound and media, is on by default in the browser and off in the desktop
  app. Live camera and microphone input is never kept.
- PC tools in Configuration says what it is for.
- A firmware version's build card shows only while its installer is loaded.
- Actions › From the phone lists the operator network's numbers to call and message, the echo test and music on hold
  among them.
- Home's phone list stays current by itself.
- A copy of the phone's screen at another size stays sharp, and a screen drawn smaller than its pixels keeps every row.
- Menus give the keyboard back to their button when they close, and never take it from a field being typed in.
- The status bar's hint stays clear of an open menu drawer.
- Monolith is the only look; Folio is gone. Lines, fills, hover and focus are quieter and the same across the apps.

### Storage

- When the browser's storage is full, a file being replaced is no longer left empty: a small file keeps its old
  contents, a large one is completed at the next start, and the app says so.
- A snapshot is reported saved only once it is stored, and the snapshot list always shows it. A snapshot that cannot
  be stored says why.
- In the browser, Export, Duplicate, Delete and closing a phone wait for every earlier write.
- Settings › Storage… says what each part takes, removes files no phone uses, and can clear all data.

### Network

- The emulated network is called ngfxe, and the phones show that name.
- Browsing works with the phones' own DSP code (LLE mode).
- TCP's timeouts follow the standard more closely, so slow pages load more reliably.
- A multimedia message the phone has no settings for says so, and how to get them.
- A Java app offered over the air stays with the phone and says where it appears.

### Catalog browser and firmware studio

- The catalog's filter values are a finger's height apart again, with each count beside its value.
- The firmware studio fits a narrow window: its table, checks and status bar fit a phone's width, and Settings is on
  its menu.

## 0.3.0 — 2026-12-03

Skins move to a new format with an editor, the product catalog moves into this repository, and the emulated operator
sends each phone the settings it takes.

### Skins

- Skins use the format `ngfxe.skin/5` ([the format](docs/formats/skin.md)). A skin holds one or more looks (pictures
  of each side, the generic phone in a set of colours, or a 3D model, which the app skips), lists the phones it fits
  by type designator, and has one free-text description. Outlines are points with handles, as SVG and drawing programs
  store curves, and a picture may be an SVG drawing. Skins of earlier formats are refused, and the skin editor's
  earlier drafts are discarded.
- The built-in skins are in the new format, their keys redrawn by hand and carried to every colour.
- The skin editor, behind the flag `skins.editor`, draws and corrects outlines on the picture: the Pen, rounded corners,
  bent sides, mirror mode, placing a phone's keys one after another, the check's findings, copy and paste, and a
  structure panel that adds, renames, duplicates and deletes looks and views. Changes are kept as a draft until saved
  ([the skin editor](docs/guide/skin-editor.md)).
- Outlines are imported from SVG and exported to it, in the editor and with `ngfxe skin import-svg` and `export-svg`.
- `cargo xtask skins take` writes a corrected copy of a built-in skin back over the built-in.
- The Skins page shows the skins as a gallery, and deleting a skin from Configuration asks first, as the Skins page
  does.
- The editor holds a skin's id to 64 characters, reads an SVG picture's `viewBox` as the core reads it, and exports a
  built-in picture given a licence only with a source.

### The product catalog

- The product catalog's facts move into this repository (`src/product-catalog/`) and its pictures into the assets
  (`product-catalog/`); it is no longer a submodule. `cargo xtask catalog check`, `gen` and `withdraw` check it, write
  its tables and take a picture down.
- The catalog's pages describe its facts alone. What ngfxe builds of each family is in
  [the family pages](docs/architecture/families/upp.md), and how far it covers each part in
  [hardware coverage](docs/architecture/hardware-coverage.md).
- The catalog browser moves in too (`src/product-catalog/apps/ngfxe-catalog-browser`; `npm start` serves it at
  `http://127.0.0.1:8460/`). It reads the facts from `src/product-catalog/data/` and the pictures from the assets, and
  reads them again when the files change.
- The browser is rebuilt on ngfxe's UI kit and theme, with the app's top bar, Settings, palette, tables and status bar,
  from a phone's width to a wide window, with a mouse or a finger.

### Network and messages

- After a phone first registers, the emulated operator sends it every setting its build takes, in the form it reads:
  internet, multimedia messages and, on the 5140, push-to-talk. A multimedia message no longer ends in *Check
  multimedia settings*. `ngfxe run --settings-in STEP:internet|mms|ptt|all` sends a set by name.
- GPRS downloads in acknowledged mode: a block the phone reports missing is sent again, so a multimedia message sent
  right after the operator's welcome goes through.
- A received multimedia message shows its real date. The date was counted from 2000 where the format counts from 1970,
  so a message said 1996-01-01.
- On Windows, a relay or bridge connection no longer stays open inside a program ngfxe starts (*Open folder*, the
  restart after an update).

### The apps

- An import reads each file before it keeps it: only a flash image of a phone ngfxe runs is kept, and the import says
  why it left any other file out.
- A phone's sensors are a section of its configuration, and the 5140's compass says when it needs turning.
- Captured sounds say when they were captured, and the configuration sets how many a phone keeps.
- *Actions › Install* installs the phone's content; skins are imported on the Skins page.
- The words are the same everywhere: *Import*, *Start new*, *flash image*, *Tested*, *multimedia message*. The
  settings rows and the Configuration panel are laid out alike, with a mouse and under a finger.
- On a slow or busy computer, a camera that takes long to start is no longer reported as failed.
- A JAD saved with a byte-order mark or CR line ends is read the same everywhere, and a malformed one is refused with
  its line number.

### Tools

- `ngfxe run`'s help uses the apps' words (`--flash IMAGE`). `ngfxe fbus send` refuses a sign in its hex (it read `+a`
  as 0x0A) and a type of more than two digits.
- The firmware studio's labels and notices are in sentence case, with plainer words for messages lost on the desktop
  channel, and it suggests a file name Windows accepts when it exports a node named like a device (`CON`, `aux.bin`) or
  too long. `ngfxe-fw` has plainer `--help`.
- Data package hex fields and DCT4Crypt key files take hex digits only, and ZipCrypto keys are wiped after use.
- `cargo xtask npm licences` parses SPDX expressions, reads the Workers' deploy lock too, and holds shipped packages to
  their exceptions; `npm run check` runs the root `node:test` suites. The measurement tools refuse unknown or malformed
  settings and print one kind of median. The Linux gate image checks the nextest download's SHA-256.

## 0.2.1 — 2026-11-27

Fixes to the apps' pages in small and resized windows.

- Resizing the window while a phone runs no longer logs a "ResizeObserver loop" error (seen in the desktop app):
  the phone's status bar fits its new size a frame later, and looks as before.
- Home › Skins fits every window: a package's long title wraps in its card instead of widening the page past the
  window, so nothing is cut at its edge; each card's picture is a square at its top, the page's buttons wrap where there
  is no room, and the page ends with Home's status bar.
- The bars' tooltips: a button whose name is in sight (Home's Skins, the website and source links, a running
  phone's Stop) no longer shows a tooltip that only repeats it; where only its icon shows, the tooltip still names it.

## 0.2.0 — 2026-11-27

The first release.

- Five phones run on their own firmware, each phone's DSP on its own program: the Nokia 6220 (RH-20), 6610i
  (RM-37), 3220 (RH-37), 5140 (NPL-5) and 7250i (NHL-4JX). What works on each is in
  [what runs today](README.md#what-runs-today); what is simplified, in
  [the known limitations](docs/reference/known-limitations.md). The Nokia 6230 (RH-12, the TIKU chip) runs its firmware
  to its idle screen in a developer build of the command line (`--features tiku`), with no radio, cable, memory card or
  microphone; the apps do not offer it yet.
- The downloads: `ngfxe-windows-x64-portable.zip`, the desktop app, and `ngfxe-fw-studio-windows-x64-portable.zip`,
  the firmware studio. Unzip and run, nothing to install. They need Windows 10 or 11, 64-bit, with the WebView2 runtime,
  which Windows 10 and 11 include (where it is missing:
  [Microsoft's WebView2 page](https://developer.microsoft.com/microsoft-edge/webview2/)). The programs are not signed,
  so Windows may warn before it runs them. There is no macOS or Linux build yet.
- The web app, at [ngfxe.com](https://ngfxe.com), needs Chrome or Edge 96, Firefox 114 or Safari 16.4, or later.
- No firmware is included in the repository. You provide your own: Nokia's Phoenix data package installers (.exe)
  directly, or the unpacked firmware files. The apps build the flash image on your computer. A registry can offer
  pre-built flash images: the web app lists ngfxe's, and the desktop app asks none until you turn one on.
- The command line (`ngfxe`), the firmware tools (`ngfxe-fw`) and their studio, the product catalog, the gateway and
  the generic deployment files.
