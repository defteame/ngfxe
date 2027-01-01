<!-- SPDX-License-Identifier: MPL-2.0 -->

# Running ngfxe

How to run ngfxe and what you can do with a phone in it. This page is for people who use the apps, and for people who
build ngfxe themselves.

ngfxe runs as a desktop app, a web app, an Android app and a command line. They are front ends over one emulator core
([the apps](../architecture/apps.md)). No firmware is included in the repository: you provide your own
([the firmware you bring](#the-firmware-you-bring)).

On this page:

- [Ways to run it](#ways-to-run-it)
- [The firmware you bring](#the-firmware-you-bring), and your first phone
- [Using a phone](#using-a-phone): content, calls and messages, accessories, skins
- [PC tools](#pc-tools)
- [Your data](#your-data)
- [Building from source](#building-from-source)
- [The desktop app](#the-desktop-app), [the web app](#the-web-app) and [the command line](#the-command-line): how to
  build and start each
- [The Android app](#the-android-app): how to install it, and what is different in it
- [Where things are kept](#where-things-are-kept)
- [Common problems](#common-problems)

## Ways to run it

- Without building anything: the README's [Run it](../../README.md#run-it) has the web app's address and the Windows
  download, and its [Your first phone](../../README.md#your-first-phone) has the first steps in short.
- From source: [build it](#building-from-source), then start [the desktop app](#the-desktop-app),
  [the web app](#the-web-app) or [the command line](#the-command-line).
- To look around first, add `?core=demo` to the web app's address for a made-up phone.
- To serve ngfxe to others, see [hosting ngfxe yourself](self-hosting.md).

To run the apps you need:

- for the web app, Chrome or Edge 96, Firefox 114, or Safari 16.4 or later: the first versions with every feature it
  needs, by [MDN's compatibility data](https://github.com/mdn/browser-compat-data). An older browser is told what it
  lacks.
- for the desktop app, the [WebView2](https://developer.microsoft.com/microsoft-edge/webview2/) runtime, which
  Windows 10 and 11 have.

In the apps, *Guide* in the top bar (*Help › Quick guide* beside a running phone) says in a minute what ngfxe is, what
it needs and how to use it.

## The firmware you bring

ngfxe takes every version of the firmware Nokia made for its sixteen phones
([what runs today](../../README.md#what-runs-today)), in any language and for any operator. From Nokia's own files, its
factory builds the phone's flash image: the phone's whole flash memory in one file. One or two versions of each phone
are tested. Any other is built by the same rules, and its image is marked *untested version*.

| You bring | Taken |
|---|---|
| the data package installer: the Windows setup program (`.exe`) that installs a phone's firmware for Nokia's service software, the full package | yes |
| an archive of it, or of the package's files (`.zip`, `.7z`, `.rar`) | yes |
| the package's files unpacked, or a folder of them | yes |
| a folder with installers in it | yes |
| your product file (`.pm`), saved from a phone by the service software; it is never inside the installer | optional on the 6220, the 6610i, the 7250i and the 3100's 06.31; the others are built without one, and leave yours out |
| an update package (language or content packs only) | no: add the full package |
| a flash image read from a phone | no: it runs as it is (*New from flash image*); one read off the chip, its MCU stored scrambled, runs once the firmware studio (its `@die`) or `ngfxe-fw die unscramble` makes its flash image |

- Files are identified by their content, whatever their names. Only the files of the 7710 and the 9500 have to keep the
  names of the package: a name says which language the file is for.
- Of a package's files you need one variant's: the phone's software, a language pack, and the content pack that goes
  with it. The 1100, the 1600, the 2300, the 6600, the 7610, the 7710 and the 8310 have no content pack, but the 1600
  also needs its NAI file, which holds the main menu. It has the letters of its language pack: `rh640_nai7.02ed` goes
  with `rh64_07.02ed`. The 9500's is its user disk (`.u01`), named like its language file (`.l01`). The version's card
  names the file that is missing.
- A later package of the 6600, the 7710 or the 9500 may hold languages without the phone's software. Add the earlier
  package of the same version too.
- A content pack is the one file whose name matters, so don't rename it: it ends in the letter of its language pack
  (`.ucp_e`), on the 3100 between `x` and `1` (`.ucp_xb1` goes with `b`). An operator's pack ends in another name
  (`.ucp_ora_pl`), which doesn't say its language pack. Add the package's product-code files (`.ini`) too: they say
  which packs go together.
- An installer is opened, never run.
- For a known build the installer is enough: the phone sets itself up at its first start, as a new one does. The 6230,
  the 6600, the 7610, the 7710 and the 9500 make this first start while their flash image is built, so building one
  takes a few minutes. Some versions then ask for the time and the date when you start them.
- The 9500 also needs the installer of a Nokia 9300. The 9500's memory is written with a flash loader that its own
  package lacks, and ngfxe takes only that file from the 9300's. The version's card names the installer.
- With your product file, a 6220, a 6610i, a 7250i or a 3100 with 06.31 starts with that phone's settings. The others
  are built from the installer alone.
- Another package of a tested version may have other languages, or other files under the same names. Its image is an
  *untested variant* and has a name of its own; it never takes the tested image's place.

### In the apps

<a id="building-a-phone-image-in-the-apps"></a>To build a flash image and start a phone from it:

1. In *All phones*, under *Start new*, open the phone's card and choose *New from firmware files*.
2. Drop or choose your files: the installer, and your product file if you have one. You can add several at once. *What
   files can I use?* lists what is taken.
3. The installer's version gets a card with its files and the variant. Choose its *Build* button, which names the
   version. It makes the flash image on this computer, and says whether it is identical to the tested image.
4. Choose *Start*. It first opens *New phone instance*: give the phone a name, change its configuration if you wish,
   and choose *Start*.

About the version's card:

- Once the image of that version and variant is here, the card has *Start* and *Rebuild…*. *Rebuild…* asks first
  (*Rebuild and replace*). The phone instances made from the image keep their memory. The desktop app says *Already up
  to date* where your files would make the image that is here.
- The card lasts while the installer is on the page. Its × or leaving the page takes it away. The image keeps its
  *Start* under *New from flash image*.
- A build goes on when you leave the model's page. The page shows it again, with *Cancel*, when you come back.
- In the Android app a build also goes on while you use another app or the screen is off, and a notification says how
  far it is. The phones that make their first start while they are built take many minutes there and warm the device, so
  have it on its charger.

The flash image then appears under *New from flash image*, as *Built from firmware*.

*Import flash image*, in the same place, adds a flash image you have. Each file is read before it is kept. A file that
is no flash image of a phone ngfxe runs (a Java app, a picture, another phone's firmware) is not imported. The import
says why, and where the file goes if the app takes it elsewhere: *Install content…* on a running phone, the Skin
editor, or *New from firmware files*.

A browser may clear its storage: [keep your phones](#keeping-your-phones).

### On the command line

With `ngfxe`, [the command line](#the-command-line):

```sh
ngfxe factory build --installer RH-20_DP_ver_14_0_mcusw_06_34.exe              # the installer, or an archive
ngfxe factory build --installer RH-20_DP_ver_14_0_mcusw_06_34.exe --pm 6220.pm # with your product file
ngfxe factory variants --installer RH-20_DP_ver_14_0_mcusw_06_34.exe           # its language variants
ngfxe factory build --installer my-files                                       # a folder of the package's files
```

For the 9500, name both installers, each after an `--installer` of its own.

The flash image goes into the cache. The build says where, and whether it is the tested image. `--variant` or
`--language` builds another variant.

To build known builds by name, keep the installers in one folder (`NGFXE_FIRMWARES`). The tested images of the 6220,
the 6610i, the 7250i and the 3100's 06.31 also take their product files, from the corpus folder (`NGFXE_CORPUS`);
`--no-product-file` builds from the installers alone. Then:

| Command | Does |
|---|---|
| `ngfxe library index` | indexes both folders |
| `ngfxe library check` | says which builds' files it found |
| `ngfxe factory build [BUILD…]` | builds them |
| `ngfxe factory list` | shows the cache |

### Registries

<a id="registry"></a>A registry offers pre-built flash images to download
([registries](../architecture/registry.md)).

A model's *New from flash image* lists all its flash images: the registry's first (*Registry*), then those *Built from
firmware*, then those *Imported*. On an image:

| Button | Does |
|---|---|
| *Start* | starts a new phone instance from the image |
| *Download and start* | downloads the image first, checked byte for byte. × cancels, and a later try resumes |
| *Export flash image* | saves the image as a file. The images of the 6230, the 7710 and the 9500 are two files with one name (`.nor` and `.nand`): import both together |
| *Remove*, or *Delete* for an imported image | takes the image away. A phone instance made from it needs it only until its first run |

A snapshot's ⋯ menu has *Export flash image* too. There it saves the phone's flash memory as it was when the snapshot
was taken, the second file of a 6230, a 7710 or a 9500 beside it (`ngfxe snapshot media` on the command line).

A version reads as its build's card spells it (*V 04.07*). Where the phone spells it another way (*V a4.07*), the
version's tooltip says so.

Which registry is asked depends on the program:

- The web app asks the registry its `env.json` names. ngfxe's own registry, `https://files.ngfxe.com/registry.json`,
  answers ngfxe's own sites only. A web app you run yourself lists the flash images of a registry of yours, and those
  you build or import.
- The desktop app and the Android app ask none until you turn one on. The banner above a model's list offers ngfxe's
  registry. *Settings › Registries…* adds others by address (with their signing key, if you have it), orders them and
  turns them on or off. `NGFXE_IMAGE_SERVER` names one registry to ask instead.
- The command line asks the one you name: `ngfxe images list --server ngfxe` for ngfxe's, or `--server URL|DIR`.

`ngfxe factory publish --out DIR` makes a registry of your own flash images, in a folder outside any git work tree
([the format](../formats/registry.md)). They are Nokia's firmware: keep such a registry to people you know have the
right to them.

## Using a phone

To leave a running phone or go to another one, choose *All phones* at the start of its bar (at the top of its menu on a
phone's window). It asks first how to stop the phone and what to keep.

On a computer you can use [the keyboard](keyboard.md) for the phone's keys: the digits are the digits, F3 calls and F4
ends a call.

### Fast start

A phone starts at its own speed, as a real one does. With *Fast start*, in *Configuration* under *Look and feel*, it
starts as fast as your computer can. It is on for the 9500 and the 7710, which take a minute or more to start, and off
for the other phones. Once you switch it on or off, that counts for every phone, from its next start.

- The start tune and every other sound keep their normal speed. The screen can be a little ahead of them.
- The phone goes on at its own speed once it is ready, and at once when you press a key, touch its screen, pause it or
  connect a PC tool.
- It helps most with the 9500, the 7710, the 7610 and the 6600, which are silent for most of their start. The other
  phones gain less.
- The phone's clock is ahead by the time you saved. The network sets it right as a minute begins, once you have left the
  phone alone for half a minute with its display's light out.
- A phone that goes on from a snapshot does not start, so nothing changes for it.

### The 9500 and the 7710

You hold these two sideways, so the apps can also show only their screen and keys, both larger. Choose between *Screen
and keys* and *Whole phone* at the top of *View*. Your choice is kept for that phone, on a phone's screen once for
upright and once for sideways.

- On a phone's screen the page lies on its side: turn your phone as well. The open 9500 starts with *Screen and keys*
  there, since the keys of its picture are too small for a finger. The 7710 starts whole, and with *Screen and keys*
  once your phone is on its side. *Upright* in *View* puts the display in the middle and the keys under it.
- With *Screen and keys*, the 7710 has a key with a blue sign at the lower right. It puts the keys in a row below the
  display, or back at both its sides. ngfxe starts with the one that makes the display larger, and keeps your choice.
- Spread two fingers on the display to make it larger, or turn the mouse wheel over it with Ctrl held. The keys stay as
  they are. Two fingers move the larger display, and one finger presses it as before. With *Whole phone* two fingers do
  the same with the phone. *Fit* in *View* brings it back, and so do two fingers drawn together.
- On a computer, the mouse wheel over the display presses the up and down keys. Once the display is larger than its
  place, the wheel scrolls it.
- *ABC 123* shows the 9500's letters, and *Arrows* goes back to the keys for getting about. Tap Shift, Ctrl or Chr once
  to keep it down for the next key.
- The four buttons beside the 9500's display do what the words next to them say. With *Screen and keys*, tap the words
  themselves. In *Upright* they are the keys *Command 1* to *Command 4*, and *View* can put the display's words on them.
- *Close lid* and *Open lid* close and open the 9500, and so does F8. Closed, it is a telephone with a small display and
  its own keys: letters are typed with the lid open.
- Every start of the 9500 begins closed, and ngfxe switches the telephone on for you. The small display stays dark for
  about 50 seconds until then, and the bar under the phone says how far the start is. You can open the lid at any time. A
  snapshot comes back as you left it.
- If the telephone is off, you can switch it on with the lid open. ngfxe closes the lid for a few seconds, holds the
  power key and opens the lid again. The page says so as long as it takes, at most a minute. Move the lid yourself
  meanwhile and it stays where you put it, with the telephone off.
- The arrow in the corner hides the bar and brings it back. On a computer you see it in full screen, on a phone always.
- *Full screen* hides the bars, and Esc leaves it again. On the open 9500 Esc is the phone's key there, and holding it
  leaves. In a browser that can't give it to the phone, Esc leaves at once.
- On a phone, a 7710 or an open 9500 takes the whole screen by itself once you turn your phone on its side, and the bar
  goes until you tap the arrow.
- The 9500 dims its large display when you leave it alone, and after some minutes the display goes black, as on the
  phone. Any key lights it again.
- About two minutes after its first start, the 9500 gets a message with the operator's settings. It opens over whatever
  is on the display and takes the keys until you close it.
- Images and Music player open on a folder of their own. For the files on a memory card, choose *Change folder* there.
  In the 7710's Music player it is in *Menu › Track*, and a song you sent is in *Sounds* on the card.
- Another memory card restarts the 9500 at once. Its lid and its telephone stay as they were.
- A finger or the mouse is the 7710's pen. For small things turn on *View › Precise pen*: a glass over your finger shows
  the display under it larger, and the pen taps where you lift. Keep the finger still until a ring comes, and the pen is
  down: now it draws.
- Menu and then Zoom, the upper key right of the display, lock the 7710's keys and pen, and the same two keys unlock
  it. The 7710 also locks itself, about two minutes after the last touch. Locked, it has a small padlock at the top of
  its display. A tap then switches the light on, and the 7710 shows for a moment which two keys unlock it.
- The 7710 answers the pen faster without its touch sounds: *Desk › Profiles › General › Personalise*, then *Touch
  screen tones*: *Off*, and *Done*.
- About four minutes after its first start, the 7710 gets a message with the operator's settings. Tap *Save* to keep
  them.

### Installing content

A running phone takes these files. The 8310 takes business cards alone, over infrared. The 1600, the 2300 and the 1100
take none, so the apps leave the actions below out on them.

| Content | Files |
|---|---|
| Java games and apps | `.jar`, with or without its `.jad` |
| ringtones | `.mid`, `.midi`, `.ott`, `.nrt` |
| pictures | `.jpg`, `.gif`, `.png`, `.bmp`, `.wbmp` |
| business cards | `.vcf` |
| calendar entries (not on the 3220 and the 3100) | `.vcs` |

To install a file in the apps, do one of these:

- drop it on the page;
- use *Install content…* in the phone's *Actions*;
- use *Add files…* in its [phone content](phone-content.md).

On the command line, run `ngfxe run --install FILE…`.

The phone's own firmware installs it, as from a PC ([content install](../architecture/apps.md#content-install)).

A card opens beside the phone: *Send and receive files*, or *Install queue* on a phone without infrared or Bluetooth.
The file that is being sent, or waits for you, stands at its top. The others are in the list under it, as *Not sent*,
*Waiting* and *Done*:

- *On the phone* marks a step of yours, such as turning infrared on, accepting a message or entering a code. ngfxe
  doesn't see the phone's questions, so it says *if the phone asks* where it may ask nothing.
- If the phone has a file of that name already, choose *Replace* or *Keep both*. Nothing is written until you do.
- Files you add go to the end of *Waiting*, and the list shows them there.
- A file that did not go says why. *Send again* tries once more, where that can help.
- Press a row to see the file's own name and where it goes.
- × takes a file off the list. *Clear* does that for all of *Not sent* or *Done*. What was installed stays on the
  phone.
- × on a file that is being sent cancels it, and the next one goes on. What the phone already took of it is deleted
  again. If the phone keeps any of it (a file you changed on the phone meanwhile), the row says which file to delete in
  *Phone content*.
- *Cancel all* is for the files under *Waiting*. The one at the top has its own ×.

Where the phone takes content by more than one way, *Send by* at the top of the card chooses it before
anything is sent: *Cable*, *Infrared*, *Bluetooth*, or *Best for each file* (each kind's own first way).

- The phone keeps the choice, and an export takes it along.
- With *Infrared* or *Bluetooth*, the queue says first what to do on the phone (turn it on). What goes by Bluetooth
  waits until it is on.
- A file the chosen way does not take goes by the way that does. The queue says before which kinds those are, and the
  file's row says it too. The 6230, for example, installs Java apps over the cable alone.
- A waiting file can still change its way: press its row.
- What waits for infrared does not hold up what goes by cable.

The 7610, the 6600, the 9500 and the 7710 have no *Send by*: the file goes by what the phone has on. Press its row to
see which way.

- The 7610, the 9500 and the 7710 take the USB cable, with nothing to turn on. A business card or a calendar entry goes
  over Bluetooth, and to the 9500 by infrared too: the row asks you to turn it on.
- The 6600 takes infrared or Bluetooth, whichever is on in the phone, and infrared if both are. With neither on, the row
  asks for infrared; turn Bluetooth on instead, and the file goes that way.
- Over Bluetooth the phone asks whether the file from "ngfxe PC" may come.
- Another way is tried only if the first did not come up at all. Once the phone has answered or asked you something, the
  file is not sent by another way: the row says why it stopped, and *Send again* goes the same way.

The 7610, the 9500 and the 7710 take files and apps over their USB cable. ngfxe puts the cable into the phone by itself
and takes it out again afterwards. A headset comes out for it and goes back in. An app brings up the phone's own
installer: answer its questions on the phone. The row says when the app is installed.

- On the 9500 and the 7710 a file goes onto the memory card, into *Images*, *Sounds* or *Videos*, or to its top. With no
  card in, or no room on it, the file goes into *My files*. An app always does, into *Downloaded* there.
- The 9500's installer asks for a group at *Add to Desk*: press *Select* first, then *OK*.

*Java app over the air…*, in the *Network* group, puts a `.jad` and its `.jar` on the operator's home page, as an
operator offered apps in 2004. To install the app from there:

1. Save the operator's settings on the phone ([calls and messages](#calls-and-messages)).
2. Open the home page: *Services › Home*, or on the 3220 and the 6020 *Web › Home*.
3. Follow the app's link.

The phone keeps what it was offered (at most 8 apps, 316 KB each). It is offered again each time the phone starts, and
*Export phone instance…* takes it along.

#### Received from the phone

A phone that sends files over infrared or Bluetooth finds *ngfxe PC*. Choose *Send* in the phone, as you would beside a
real PC. The card beside the phone opens with the file's name and size, and a small picture if it is one.

- *Save* writes it where the browser puts downloads, or where you say in the desktop app. *Save all* saves several at
  once. Nothing is written before you press it.
- A contact or a calendar entry is saved as the file the phone sent (`.vcf`, `.vcs`).
- Files you have not saved are kept until the phone is stopped. × on one asks before it is deleted.
- To give a file to another phone in ngfxe, press *Save*. Then start the other phone and send it the saved file, in
  *Send and receive files* or *Install content…* ([installing content](#installing-content)). The phones do not reach
  each other directly.
- The 6610i sends a contact this way (*Send bus. card*). *Send* in its Gallery makes a picture message instead.
- On these phones the menu's entry is *Send and receive files*, for both ways. They are the phones with infrared (the
  6220, 6610i, 5140, 7250i, 8310, 6020, 6230, 6600 and 9500) and, over Bluetooth, the 7610 and the 7710.

The 7610 and the 6600 also upload pictures, with the *Image uploader* of their Gallery. They go to a place inside ngfxe
that reaches nobody else, and come to the same card. Save the operator's settings on the phone first. Then choose
*Gallery*, *Images*, *Options*, *Image uploader*, *Settings*, take the access point *ngfxe* and type the address
`http://pictures.operator`, with any user name and password. *Upload*, in the same menu, sends the picture you are on, or
those you marked.

- It doesn't matter which folder you choose on the phone. The name of a folder you make there isn't kept.
- A picture can have up to 1 MB. The phone says so when it couldn't upload one.
- The card holds 500 uploaded pictures, 128 MB together. It says when one wasn't kept because it is full.

### The phone's content

*Phone content*, beside a running phone and (as *Phone content…*) in a phone's ⋯ menu in *All phones*, shows what a
phone holds: its photos, tones, apps and other files, and its contacts, messages, calendar and calls. It saves the ones
you choose and adds files to a running phone. *Export all content…* takes everything. The 8310 has no files, so it shows
the contacts, messages, calendar and calls alone, while it runs. The 1600, the 2300 and the 1100 have no files either,
and give their own contacts alone. [Phone content](phone-content.md) has the rest.

### Calls and messages

With *Emulate operator network* on, the phone calls and sends messages through the emulated operator, and the 5140
and the 6020 talk over push to talk. The 8310, the 1600, the 2300 and the 1100 have text messages only.

- *From the phone*, in the phone's *Actions*, lists the numbers and addresses that answer, and what each does.
- The *Network* group above it has the network call the phone or send it a message. A text longer than one message
  goes in parts, as many as 6, and the field counts them from the second on. A letter such as ї, or an emoji, makes
  every part hold fewer characters, as GSM's own alphabet lacks it. How many parts each phone joins into one message is
  in [Known limitations](../reference/known-limitations.md#by-feature). A text may come from a number or from a name of
  up to 11 characters (letters, digits, spaces and signs such as - & @), as a bank's or an operator's does; a call comes
  from a number.
- *Incoming multimedia message…* sends a text with a picture, a sound or a video. When the phone refuses one, ngfxe says
  so, with the message's size. The 7610 and the 6600 show nothing themselves when a video is too large for them.
- A phone can ask for a delivery report of a multimedia message it sends: *Delivery reports* in its multimedia message
  settings, *Receive report* on the 7610 and the 6600. It comes about ten seconds after the message. If the phone is off
  by then, it comes about a minute after it is on again. It stays in the phone's Inbox, on the 7610 and the 6600 under
  *Reports* in *Messaging*.
- *Incoming call…* works during a call too: the second caller waits, and the phone can answer, hold and swap the two.
  Each call has an item that ends it from the other side, such as *+15550123 hangs up*.
- Calls can be diverted to the voice mailbox, 555 0103, in the phone's own call settings. The caller leaves a message
  there, the phone shows that one is waiting, and a call to 555 0103 plays it. The number 555 0104 is always busy, so the
  phone's automatic redial has something to try.
- *Incoming message…* also sends a service message to a phone with a browser: the operator's word of a page, with a
  text. The phone shows it, and opens the page when you ask it to. With *Open the page* it has no text, and the phone
  opens the page by itself if its settings allow it: the 3220, 5140, 6020, 6220 and 6230 do once *Message filter* is
  off (in *Web* or *Services*, *Settings*, *Service inbox settings*). Some phones show it like any other, and the 6600
  and the 8310 show nothing.
- The same window sends a cell broadcast, a text on a topic from 0 to 999 that the network repeats to every phone it
  reaches. The phone shows it once cell broadcast is on in its messages menu (some phones call it *Info messages* or
  *Info service*) and the topic is among those it reads. The 1100, 2300, 6600 and 7610 show only what you send after
  that. Topic 50 carries the area's name.
- A flash message is a text the phone shows as soon as it comes. The list has it where the phone does so.
- It also sends what phones sent each other as special texts: a business card, a calendar entry, a ringtone, a logo,
  a picture message or a bookmark. The list has those the phone takes.
- *Position request*, in the same window, asks where the phone is, for a number or a name. The phone shows who asks, you
  accept or refuse on the phone, and ngfxe says what the phone answered; no position is measured or given. *If nobody
  answers* is what counts when nobody does within 20 seconds. A phone tells the network with its first message or call
  whether its software takes such requests. Until then *Send* waits. The kind isn't in the list for a phone whose
  software refuses them, as the 6600's does.

The 7610, the 6600, the 6230, the 6220, the 5140, the 3220 and the 6020 have an e-mail program. Their mailbox is inside
ngfxe and reaches nobody else. *Incoming e-mail…*, under *Network*, puts an e-mail with a file into it, and the phone
fetches it when its e-mail program connects. The mailbox is kept with the phone. It holds 32 e-mails, 2 MB together;
when it is full, a new one takes the place of the oldest the phone has fetched. What the phone sends is under *Sent
e-mail*. Only the 7610 and the 6600 show and send files; the others have text only.

The 6220's mailbox is typed in on the phone, and *Incoming e-mail…* shows what to type: *Messages*, *E-mail*, *Open*,
then *Other options*, *Settings*, *Edit active mailbox*. The others take it from the operator's settings.

On the 6230, the 3220 and the 6020, E-mail is Nokia's own Java program, and its certificate ended in January 2016. With
a later date it says "Invalid file" or "Invalid application" the first time. Once the operator's settings are saved:

1. Set the phone's date to 2015: *Settings*, then *Time and date settings*.
2. Open E-mail once.
3. Set the date back.
4. On the 6230, switch the phone off and on. Until then its E-mail says that its settings are incomplete.

After that it opens with any date. The real phones most likely do the same (not tried).

The 7610, the 6600 and the 6230 play a stream, sound that comes from the network while it plays. *Streaming test*, a
link on the operator's home page, plays 32 seconds of test sounds from inside ngfxe. The player of the 6230 and of the
7610 gets its access point with the operator's settings. On the 6600 choose it once: open RealOne, then *Options*,
*Settings*, *Connection*, *Network*, and set *Default access point* to *ngfxe*.

The same three phones and the 6220, 6610i, 7250i, 5140, 3220 and 6020 have a Sync program, which uses SyncML.
*Synchronisation…*, under *Network* too, holds contacts, calendar entries and to-dos inside ngfxe: add .vcf, .vcs or
.ics files there, then synchronise on the phone, and both have the same. The phone's own entries come there too, its
notes among them if its Sync program has them, and *Save all* saves them as files: what address books and calendars
import, and a text for each note. To delete an entry, delete it on the phone: the next synchronisation takes it away
here too.

The phone's menu has it under *Synchronisation* in *Organiser* or *Extras*, and under *Connect.* on the 7610 and the
6600. Choose *Synchronise*; on the 3220 and the 6020 it is under *Server sync*. If the phone asks what to synchronise,
mark *Contacts* and *Calendar*, press *Done*, then *Yes* or *OK*.

The Sync settings come with all the others, but not to a new 5140, 3220 or 6020, a 6220 built without a product file,
or a 6230 kept from an earlier version: these get them from the *Synchronisation* window. Choose *send them first*
there. If the phone has to restart once before that, the window asks you first. Save the settings when they arrive; on
the 3220 and the 6020, answer *Yes* when the phone asks to activate them, and press *Done*. If one of these two says
"Selected settings invalid" later, answer *Yes* and choose *ngfxe* there. If the 6220, the 5140 or the 6230 says "Check
sync settings", open *Settings* beside *Synchronise*, then *Active Internet sync settings*, and choose the last *ngfxe*.

The 7610, 6230, 3220 and 6020 also synchronise with a computer over their cable, and the 6220, the 5140 and a 6020 with
software 3.52 by infrared, which you turn on first. Set the phone's clock, leave it at its start screen, and choose
*Synchronise over the cable* (over the USB cable on the 7610 and the 6230) or *Synchronise by infrared* in the same
window: it needs no Sync settings, and the entries are the same ones. At the end the phone shows a result; press OK
there before the next time. The 7610 shows none. If the phone stops halfway, choose it again: nothing is doubled. The
5140, the 3220 and the 6020 have to restart once before the first time, and the window asks you before it does that.

The 9500 and the 7710 synchronise their contacts and calendar this way alone, over the USB cable, and show no result.
Leave the phone at its desk and choose *Synchronise over the cable*. Their notes are not synchronised.

The 7610, the 9500 and the 7710 can do it over Bluetooth too. Turn the phone's Bluetooth on, set its clock, leave it at
its start screen or its desk and choose *Synchronise over Bluetooth*. The first time, the phone asks for a code: enter
1234. Each time, it asks whether *ngfxe PC* may connect: answer *Yes*, or *Accept* on the 9500 and the 7710.

Of the 6220, only software 6.34 synchronises here. With 4.08, a phone switched off in the middle of a synchronisation
may not synchronise its contacts again until they are all deleted; other versions are treated the same.

Let a synchronisation come to its end, or stop it with *Quit*. A phone switched off in the middle of one (any but the
7610 and the 6600) no longer says which of its contacts are new, changed or deleted. A new or changed one comes once it
is changed on the phone again. One deleted there stays here, and does not go back to the phone by itself.

New contacts and calendar entries can be added at any time. If a file has entries that the phone has too, add it before
the first synchronisation: added later, they show up twice, in the window at once and on the phone after the next
synchronisation; delete the doubles on the phone then.

The window keeps its entries while the phone runs, also when you switch the phone off and on, and snapshots keep them
too. Any other restart (*Restart now*, *Start again*, or *Stop…* and a new start) empties the window. The phone keeps
what it has, and the next synchronisation brings it back here; a phone that was switched off in the middle of one may
bring back only a few of its contacts. If some entries had not reached the phone yet, add their files again before that
synchronisation.

A 6610i or a 7250i that is switched off in the middle of a synchronisation may stop with *Run ended*. Choose *Start from
before the failure*: the window keeps its entries then. If the phone goes off once more, switch it on. The next
synchronisation brings the entries to the phone.

Browsing, multimedia messages, e-mail, streams and synchronisation need the operator's settings. The network sends them
to a new phone once, about 15 seconds after it first registers. Save them when the phone shows them. If the phone is
switched off before they arrive, or its network is off, they come at a later start. Once they have arrived, they don't
come by themselves again: to get them again, choose *Send all settings* in the *Phone* menu. That is also the way for a
phone kept from an earlier version. A phone reset to its factory state gets them as a new one does, and so does one
started from a snapshot from before they arrived.

A text message the phone receives goes to its SIM card first. The card is kept with the phone between starts, with
its contacts and messages. *Reset to factory state…*, in the phone's ⋯ menu in *All phones*, puts a new one in.

The card holds 10 names, on the 6230 100. Its codes are PIN 1234, PIN2 5678, PUK 12345678 and PUK2 87654321. The PIN is
asked for once you switch that on in the phone, or with *Test SIM, asks for its PIN* in its *Configuration*, where you
choose the PIN. Choosing another one there also replaces a forgotten PIN. A phone kept from before gets this card at its
next start, with the contacts and messages of its own. `ngfxe run` has it with `--sim full`.

### Service codes

What these codes do when typed at the idle screen:

| Code | What the phone does | Phones |
|---|---|---|
| `*#0000#` | Shows the firmware's version, the version's date and the phone's type. | all |
| `*3370#`, `#3370#`, `*4720#`, `#4720#` | Asks whether to change the active speech codec (EFR on or off, half rate on or off). OK restarts the 3100 and the 8310. | 5140, 3100 (03.10), 8310 |
| `*#7220#`, `*#7230#` | Turns PCCCH support on or off, says so and restarts. | 6610i, 7250i, 3100, 8310 |
| `*#06#` | Shows question marks: the IMEI is not emulated. | all |
| `*#92702689#` | Shows the warranty screen, its fields empty: not emulated. | all |

The 9500 and the 7710 are not checked with any of them, though they count to "all" here.

Type them without the call key. On a phone not listed for a code, the code stays on the screen as typed. With the
call key the 6610i and the 7250i then say "Check network services" (the 6610i says "Request not completed" in its
first minute).

### Date and time

With *Emulate operator network* on, the network sends the phone its date and time each time the phone starts, as real
networks do. In the apps it is your computer's clock and time zone. The phone takes it if its own setting says so:
Settings › Time and date settings › Auto-update of date & time. On the 8310, the 2300 and the 1100 it is under Settings ›
Time settings, on the 1600 under Clock › Time settings. On the 7610 it is Settings › Date and time › Auto time update,
on the 6600 the same under Tools › Settings.

- A new phone has it On and sets its clock as it finds the network. Nokia's phones left the factory with it Off, and
  a phone you already have keeps the setting it has.
- A Nokia 6230, 7610 or 6600 kept from an earlier version has it Off. Switch it on in the phone's own menu. The 7610
  and the 6600 restart for it.
- After a full reset (`*#7370#`) the 7610 and the 6600 ask for the time and the date again, and the setting is Off.
  Switch it on again and answer *Yes* to the restart. The 7610 then asks once more: press *OK* twice, and the network's
  time takes their place.
- A 7610 or 6600 that is closed or switched off within about a minute and a half of its start can ask for the time and
  date once more at its next start. Press *OK* twice, and the network's time takes their place.
- Confirm first asks "Update date and time of the phone?" each time. Off takes nothing.
- While you pause a phone, your computer sleeps or the browser stops a page in the background, the phone's clock stands
  still too. If that lasted a minute or more, or the phone goes on from a snapshot, the network sends it the time again,
  but not while you use the phone, because that would slow it down for some seconds. Until then it shows the old time. It
  gets the new one with its next call or text, or as a minute begins once you have left it alone for half a minute, with
  its display's light out, no call and nothing playing.
- The idle screen shows the clock only once Clock › Show clock is on.

On the command line the network's clock starts at 2026-01-01 00:00 UTC, so every run sees the same time. `--net
clock=SECONDS,zone=+HH:MM` gives another, and `--net time=off` sends none. `--time-in STEP:SECONDS,+HH:MM` sets it anew
while the phone runs and pages the phone for it.

### Accessories

The charger and the SIM card have their switches in the phone's *Configuration*, and their rows in *Actions ›
Connectors*. So has the headset of the 8310, the 1600, the 2300 and the 1100, which have a socket of their own for it.

The other phones' Pop-Port takes one accessory at a time. It is one choice, in both places:

- *None*;
- *Headset*, the basic one;
- *Stereo headset*, on the Nokia 7710: the phone plays music and the radio in stereo;
- *USB cable*, on the Nokia 7610, 9500 and 7710: a PC is at its other end. Here it does not charge the phone;
- an identified accessory the phone's build takes: an identified headset, a loopset, a handsfree, a car kit or a music
  stand.

Choose it before a start or while the phone runs. *Headset button* presses the button of either headset, of the loopset
and of the music stand; the handsfree and the car kit have none.

### Skins

Each phone has a built-in skin: pictures of the real phone. *Generic* draws any phone from its keys.

- Choose one in *View › Look*, and a phone's other sides in *View › Views*.
- *Generic* is the desktop app's `--look drawn`. Its `--look photo` is the skin's picture, a photo or a drawing.
- The black-and-white screens of the 8310, the 2300 and the 1100 are drawn as the real ones look from near: a fine grid
  between the dots, their soft shadow and the grain of the glass, and on the 8310 the frame's shade on the glass.
  *Realistic LCD*, in the phone's *Configuration* under *Look and feel*, turns them off. *Strength*, under it, makes
  the grid, the shadow and the grain weaker or stronger together, from 25 % to 200 %: 100 % is the usual look. The
  grid shows once a dot is three pixels of your screen wide.
- The 8310's ringing tones, message tones and game sounds play through a small buzzer. *Buzzer sound*, in the phone's
  *Configuration* under *Sound and media*, makes them *Brighter* (the default) or *Softer*.
- To import a skin (a `.ngfxe-skin`, or a folder with a `skin.json`), drop it on the page or use *Skin editor* in
  the bar of *All phones*. *Skin editor* also exports, duplicates, renames and deletes your own.

To make a skin, see [adding a skin](adding-a-skin.md).

## PC tools

A PC tool such as [gnokii](https://github.com/pkot/gnokii) or [Gammu](https://github.com/gammu/gammu) talks to a phone
over its FBUS cable or infrared ([host links](../architecture/apps.md#host-links)).

1. Turn a link on in the phone's *Configuration*, under *PC tools*.
2. For the cable, check the link first: `ngfxe fbus identify --tcp PORT`, with `PORT` the port shown there
   ([the command line](#the-command-line) says where `ngfxe` is). It prints what the phone answered, a field a line
   (its product, model and firmware among them).
3. Point the tool at 127.0.0.1 and the port shown there. [gnokii and Gammu](#gnokii-and-gammu) has their settings.

Notes:

- A link can be turned on, moved and turned off while the phone runs.
- *PC tools* says what the link is doing, and has settings to copy.
- If the port is in use by another program, the phone runs without the link, and *PC tools* offers a free one.
- `ngfxe fbus` and `ngfxe irda` play the PC's part themselves.
- `ngfxe fbus identify` exits with 0 when the phone answered, and with 1 when it did not, answered something else, or
  the port could not be reached. A phone that is still starting is asked again, for up to five minutes
  (`--boot-timeout`).

### The web app's bridge

<a id="bridge"></a>The desktop app listens on the port itself. The web app, on ngfxe.com or served by you, needs
`ngfxe bridge` running on the same computer:

1. Download `ngfxe-windows-x64-portable.zip` from
   [the latest release](https://github.com/defteame/ngfxe/releases/latest) and unzip it. `ngfxe bridge` is part of
   it. (On macOS and Linux, build `ngfxe` from source.)
2. Open the unzipped folder, right-click in it and choose *Open in Terminal*.
3. Run `.\ngfxe bridge`, and leave that window open while a phone uses a PC tool. One is enough for every page.
4. In the page, turn the link on. The browser asks whether the site may reach other apps on this device: choose
   *Allow*. If you blocked it, allow it in the site's settings (the button beside the address) and choose *Try again*.

The tool then connects as with the desktop app: to 127.0.0.1 and the port shown in *PC tools*.

Notes:

- The page looks for the bridge only after you turn a link on.
- The bridge takes the first free port of 8432, 8532, 18432 and 28432, and the page looks at those alone.
- It serves the pages of `https://app.ngfxe.com` and of the local preview. `--allow-origin URL` adds a page you host
  yourself, and `--only` leaves ngfxe's own out.
- `--port` puts it elsewhere, for a page you serve yourself with `?links=ws://127.0.0.1:PORT` and a policy that lets
  it connect there.
- Chrome and Firefox ask as described. Safari does not let a site reach this computer: use the desktop app there.

### gnokii and Gammu

Neither has a TCP connection on Windows. Run them:

- in Docker, where `host.docker.internal` is this computer; or
- in WSL with mirrored networking (`networkingMode=mirrored` under `[wsl2]` in `.wslconfig`), where 127.0.0.1 is
  shared.

On Linux they reach 127.0.0.1 as it is. With `HOST` that address and `PORT` the cable's port:

```
# gnokii: ~/.config/gnokii/config
[global]
port = HOST:PORT
model = 6510
connection = tcp

# Gammu: ~/.gammurc, with this running beside it: socat pty,link=/tmp/phone,raw,echo=0 tcp:HOST:PORT
[gammu]
device = /tmp/phone
connection = fbus
```

Notes:

- Gammu's own `proxyfbus` connection does not work with these phones.
- A file of 30 KB takes Gammu about five seconds.
- While a tool is connected the phone runs at its own speed, even with *Speed* set to *Unlimited*, and waits a moment
  for a tool that is slow to answer.
- With the 6220's 06.34, Gammu 1.42's `identify` prints the product and the MCU version, then stops with *stack
  smashing detected*: a bug of Gammu's that one short answer of the phone sets off.
- On the 3220, Gammu's `getfolderlisting` shows one wrong size and date for every file of drive D: the phone leaves
  them out of a listing. `getfilesystem -flatall` asks for each file and is right, and the files themselves come
  whole.

#### Gammu on Windows, by the cable

1. Turn the cable on in the phone's *Configuration*, under *PC tools*, and check it with
   `ngfxe fbus identify --tcp PORT` ([PC tools](#pc-tools)). In a terminal opened in the Windows download's folder,
   that is `.\ngfxe fbus identify --tcp PORT`.
2. Open a Linux shell in Docker, or in WSL with mirrored networking. `HOST` is `host.docker.internal` in Docker and
   127.0.0.1 in WSL.
3. Install Gammu and socat. On Ubuntu, as root: `apt-get update && apt-get install gammu socat`.
4. Write Gammu's settings:

   ```sh
   cat > ~/.gammurc <<EOF
   [gammu]
   device = /tmp/phone
   connection = fbus
   EOF
   ```

5. Start socat, give it a second, then ask Gammu who the phone is:

   ```sh
   socat pty,link=/tmp/phone,raw,echo=0 tcp:HOST:PORT &
   sleep 1
   gammu identify
   ```

   Gammu names the phone's product and its MCU version. With the 6220's 06.34 it then stops with *stack smashing
   detected* (see the notes above).
6. Before Gammu runs again, stop socat if it still runs (`kill $!`): the cable takes one connection at a time. Then
   run `.\ngfxe fbus reset --tcp PORT` in the Windows terminal of step 1, and start again at step 5. Without the
   reset, the 6220 06.34, the 5140 and the 3220 leave a second Gammu's requests unanswered
   ([when a tool gets no answer](#when-a-tool-gets-no-answer)).

For the phone's infrared, Gammu goes through `ngfxe irda gateway` instead, with the settings under
[Infrared](#infrared).

### Infrared

Infrared has to be switched on in the phone each time:

| Phone | Where |
|---|---|
| 6220, 5140, 6020, 6230 | *Menu › Settings › Connectivity › Infrared* |
| 6610i, 7250i | *Menu › Connectivity › Infrared* |
| 8310 | *Menu › Infrared* |
| 6600 | *Menu › Connect. › Infrared* |
| 9500 | Chr with the right arrow |
| 3220, 3100, 7610, 7710 | they have none |

The phone switches it off again about two minutes after the last connection, the 6600 after about one.

No current system has an infrared stack. So in both apps, PC tools reach the phone's infrared through a gateway. With
the phone's infrared link on at port `PORT`:

```
ngfxe irda gateway --tcp PORT --phonet 6101 --obex 6102
```

It finds the phone, holds the link, and gives each tool a plain connection:

- Gammu with `device = socat - TCP:HOST:6101` and `connection = proxyphonet`;
- obexftp with `-n HOST:6102`.

Gammu's `proxyobex` does not work with these phones.

### Bluetooth

A phone with Bluetooth finds a computer around it, *ngfxe PC*, as soon as its Bluetooth is on. So far these are:

| Phone | Where |
|---|---|
| 6600, 7610 | *Menu › Connect. › Bluetooth* |
| 6230 | *Menu › Settings › Connectivity › Bluetooth* |
| 9500 | Chr with the left arrow |
| 7710 | *Desk › Control panel › Bluetooth*, then *Switch Bluetooth on* and *OK* |

- Files go to the phone by it [as any content does](#installing-content), and come from it with *Send › Via Bluetooth*
  ([received from the phone](#received-from-the-phone)).
- If the phone asks for a passcode for *ngfxe PC*, it is 1234.
- *Bluetooth headset*, in the phone's Configuration, puts a second device beside it, *ngfxe Headset*. Its passcode is
  0000. The phone finds it, pairs with it and connects to it as to a real one (on the 6600, *Bluetooth › Paired
  devices*; on the 6230, *Bluetooth › Search for audio enhancements*). Once it is connected, *Press the Bluetooth
  headset button* in *Actions* takes a call and ends one; with no call, it dials the last number. On the 9500 and the
  7710 a call is not heard in it.
- Your computer's own Bluetooth is not used. PC tools reach the phone by its cable or infrared, not by Bluetooth.
- On the command line, `ngfxe run --bluetooth STEP:WHAT` does the same at a given step (`ngfxe run --help`).

### The phone as a modem

A phone with infrared is a modem too, as the real one is. A program on the PC dials up through it, and gets on the
network the phone is on and, when that is on in the phone's *Configuration*, on the internet.

1. Switch infrared on in the phone ([where](#infrared)).
2. Run `ngfxe irda gateway --tcp PORT --modem 6103`, with `PORT` the infrared link's port.
3. Connect the program to port 6103 on 127.0.0.1. It speaks to the modem there: AT commands first, then PPP.

| Setting | Value |
|---|---|
| Access point | `AT+CGDCONT=1,"IP","internet"` |
| Number | `*99***1#` |
| Name and password | leave both empty |

The phone gives the PC its address and the name servers. One program at a time.

ngfxe's own trials make such a call on every phone with infrared but the 9500 and fetch a picture from the operator's
site. No system's own dialler has been tried.

### When a tool gets no answer

A phone keeps what the last tool left behind, as a real one does. One command makes it ready for any tool, with `PORT`
the cable's port:

```
ngfxe fbus reset --tcp PORT
```

| Order | What happens without it |
|---|---|
| Gammu after gnokii, or a second Gammu | the 6220 06.34, the 5140 and the 3220 leave Gammu's requests unanswered, or answer after a few tries. Gammu starts counting its messages at 0 and does not say so |
| gnokii after Gammu | gnokii ends with an error when it reads an unread text message. Gammu asked the phone for news, and gnokii does not know one kind |
| either after Nokia PC Suite's serial connection was switched off | no answer at all: the phone's cable is still a modem |

ngfxe's own installs and `ngfxe fbus` commands need none of this, and leave the phone ready for the next tool.

### Nokia PC Suite

Nokia PC Suite 5.62, which came on the 6220's sales CD, works with ngfxe from a Windows XP virtual machine. You need
your own copies of both. The machine's serial ports connect to the phone's ports in *PC tools*. With QEMU, start the
phone first, then the machine:

```
qemu-system-i386 ... -serial tcp:127.0.0.1:CABLE_PORT -serial tcp:127.0.0.1:INFRARED_PORT
```

Keep the phone running while the machine is on: QEMU on Windows ends when the phone's port closes.

Over the cable:

1. In Nokia Connection Manager, choose the serial connection and COM1.
2. If it says *No phone connected*, switch the serial connection off and on again. On the 6220 06.34 and the 3220 this
   is always needed: the phone answers after 2.14 s, and PC Suite waits 2 s.

| Phone | PC Suite 5.62 over the cable |
|---|---|
| 6220 (06.34) | connects, and everything tried worked; restoring a backup was not tried |
| 7250i, 3220 | connect and open in Phone Browser |
| 6610i | connects, listed without a picture; its Gallery opens |
| 5140 | does not connect. Infrared is the way for it, and was not tried |

Switching the serial connection off leaves the phone's cable a modem: run `ngfxe fbus reset` before you use another
tool ([when a tool gets no answer](#when-a-tool-gets-no-answer)).

Over infrared, on the 6220:

1. In Windows XP, open *Add Hardware* and add *Infrared devices*, *(Standard Infrared Port)*, *Serial Cable using IrDA
   Protocol* on COM2.
2. Switch infrared on in the phone.
3. Choose infrared in Nokia Connection Manager.

Phone Browser, Phone Editor and Content Copier worked. PC Suite 6.85 found the phone, and its backup stopped with
"Failed to open connection".

## Your data

### What the web app sends

Nothing you make is uploaded. The web app uses a server only for:

- the phone's internet, through the site's gateway. The gateway logs each request's site (never the page) under a code
  that changes daily. It keeps the address of a client that abuses it 7 days, to block it. ngfxe's hosted site keeps
  the log up to 14 days ([the log](../../src/hosting/apps/ngfxe-gateway/README.md#the-log)).
- the flash images you download.
- *Share anonymous counts*, in the Settings menu, which is off until you turn it on. It sends numbers only, with no
  id, file name or address
  ([what they are](../../src/hosting/apps/ngfxe-gateway/README.md#metrics-events-and-the-apps-counts)).

The desktop app connects directly and sends no counts.

### Keeping your phones

A browser may clear its storage, as Chrome does when the disk is full; *All phones* then names the ones that are gone.
So keep your phones:

- *Export phone instance…*, in a phone's menu, saves a zip of its memory, settings, snapshots and the Java apps
  offered to it over the air. With its history it also holds the replay logs, which say when and in which time zone
  each session ran: the network's time is your computer's.
- *Import phone instance…*, beside *Phone instances* in *All phones*, takes it back, in any browser or the desktop app.
  So does a drop on the page.
- A phone instance already there is never replaced.
- An imported one opens no port for PC tools until you turn one on, and asks before it uses your camera or
  microphone.

If the browser deletes the files of a phone while it runs, export it before you stop it. The export then holds the
phone as it is at that moment, with its memory card, but without its snapshots, screenshots and captured sounds.

### On a phone's Home Screen

Added to the Home Screen of a phone or a tablet, the web app runs full screen, without the browser's bars. It opens
offline once it has been opened with a connection. After you have run a phone, *All phones* offers it. On Android a
card there and at the foot of a phone's page offers it beside [the Android app](#the-android-app).

| Browser | How to add it |
|---|---|
| Chrome on Android | *Install* on the card, or *Install and create shortcut › Install* in Chrome's menu |
| Firefox on Android | *More › Add app to Home screen* in Firefox's menu |
| Safari on an iPhone or iPad | *Share*, then *Add to Home Screen*, with *Open as Web App* left on. On iOS 26 and later *Share* may be in a menu beside the address |
| Chrome or Firefox on an iPhone or iPad | *Share* beside the address, then *Add to Home Screen* |

*Add to Home Screen* may be further down the list. If Safari's list lacks it, *Edit Actions* at its end adds it.

On an iPhone or iPad the app on the Home Screen has storage of its own, so the phones you keep in the browser stay
there. To take one along:

1. In the browser, choose *Export phone instance…* in the phone's menu and save the zip to Files.
2. In the app on the Home Screen, choose *Import phone instance…* beside *Phone instances*.

Safari may delete what a site keeps after 7 days in which you did not use the site. The app on the Home Screen is
exempt from this ([WebKit's text](https://webkit.org/tracking-prevention/)). Keep an export all the same.

### Storage

*Settings › Storage…* shows what ngfxe keeps here, with sizes.

- *Remove leftovers…* deletes what no phone uses: unfinished downloads, and files a deleted phone or flash image left.
- *Clear all data…* deletes every phone instance, flash image, skin and setting of ngfxe in this browser or on this
  computer. In a browser, close any phone that is open in another tab first.

Before 0.3.1, deleting a phone or a flash image in Chrome could leave the browser counting nearly 4 GB used with
nothing there. *Storage…* shows what ngfxe keeps, never that figure. ngfxe corrects the browser's count as it starts,
and the wrong figure goes when the browser restarts.

### The desktop app's folders

| Copy of the desktop app | Where it keeps your data |
|---|---|
| a portable copy (the portable zip carries `portable.txt`) | everything in `data\` beside the program |
| any other copy | the phones and flash images in `%LOCALAPPDATA%\ngfxe`, the settings in `%APPDATA%\ngfxe` |
| started with `--data DIR`, or with `NGFXE_DESKTOP_DATA` set | everything in that one folder |
| started with `--portable` | everything in `data\` beside the program, as a portable copy |

*Settings › Storage…* says where and how much, and opens the folder. It also switches a portable copy to your user
folders from its next start (what is kept stays where it is).

One copy runs for each of these folders: starting ngfxe again shows the window you have open.

### Captured sounds

With the DSP in LLE mode ([LLE and HLE](../architecture/processors-and-dsp.md#lle-and-hle)), a phone keeps each sound
it plays whole, for Status to play and save. Where a busy DSP slows the phone and breaks up its sound, these are clean
copies.

- *Keep captured sounds*, in the phone's *Configuration* under *Sound and media*, is on in a browser and off in the
  desktop app until you turn it on.
- *Captured sounds kept* sets how many, the oldest let go first.
- Turning it off deletes the ones kept, and asks first.

## Building from source

Get the tools and the code, then build the program you want: [the desktop app](#the-desktop-app),
[the web app](#the-web-app) or [the command line](#the-command-line).

### What you need

- [Git](https://git-scm.com), and [Rust](https://www.rust-lang.org) through [rustup](https://rustup.rs); the pinned
  toolchain installs itself. On Windows, also Microsoft's C++ build tools, which `rustup` offers.
- [Node.js](https://nodejs.org) 22.18 or later, with npm.
- [Docker](https://www.docker.com) with Compose, only for [the local stack](self-hosting.md#the-local-stack).
- What the apps need to run ([above](#ways-to-run-it)).

### Getting the code

```sh
git clone --recurse-submodules https://github.com/defteame/ngfxe.git
```

The assets (skins, sounds, the product catalog's pictures) are a submodule: in a clone without it, run
`git submodule update --init`.

## The desktop app

```sh
cargo xtask desktop --app --release --run
cargo xtask desktop --app --release --run -- my-phone.nor --window 3 --look drawn   # with a flash image
```

This builds the web app's pages into `ngfxe-desktop` and starts it. Without `--app`, the firmware studio is built too.

```text
ngfxe-desktop [IMAGE] [--data DIR | --portable] [--keymap FILE] [--window N] [--look photo|drawn] [--skin ID]
              [--views V,...]
```

- `IMAGE` is listed and powered on, with:
  - the screen's scale (`--window`: 1 to 8, or 0 to fit);
  - its look;
  - its skin (`rh-20/grey`);
  - the views shown (`front,back`).
- `--keymap` names a keyboard map file.
- `--data DIR` and `--portable` say where your data is kept ([the desktop app's folders](#the-desktop-apps-folders)).

### Updates

A copy from a release asks GitHub for a newer one at its start and once a day, sending only its name and version.

- *Update* downloads it and checks it against the release's signed manifest.
- *Restart now* puts it in place, leaving your data as it is.
- *Update check*, in the Settings menu, turns this off.

A copy you build never asks.

### Packages

`cargo xtask desktop --bundle` makes the portable zips under `desktop-packages/` in Cargo's target folder:
`ngfxe-windows-x64-portable.zip` and the firmware studio's. The first also holds the command line, `ngfxe.exe`.
`--installers` adds unsigned per-user installers, without the command line.

## The Android app

ngfxe for Android runs every phone ngfxe has and does what the Windows and web apps do. [PC tools](#pc-tools) are the
exception: use the Windows or web app for them.

Phones may run more slowly than the real ones. On a mid-range device each runs at full speed when idle. Ringing and
calls are slower, and so is their sound:

| Phones | Ringing and calls, of the real phone's speed |
|---|---|
| 1100, 1600, 2300, 3100, 3220, 5140, 6020, 6220, 6610i, 7250i, 8310 | 35 to 98 % |
| 6230, 6600, 7610 | 25 to 70 % |
| 7710, 9500 | 20 to 60 % |

Songs on the 7710 and the 9500 are slower too, at 60 to 80 %. A start takes longer than on the real phone: about a
minute on most, one and a half to two and a half on the 6600 and the 7610, four to five on the 7710 and six to seven on
the 9500.

On the 6220 and the 6610i the DSP's stand-in (HLE) keeps up in calls too: choose it under *DSP* in the phone's
configuration.

You need Android 10 or later, a 64-bit ARM processor, and Android System WebView 116 or later, which your app store keeps
up to date.

1. On the device, download `ngfxe-android.apk` from
   [its release](https://github.com/defteame/ngfxe/releases/tag/android-v0.5.1). In a browser on Android the web app has
   it too: *Download the Android app*, in the *Help* and *Settings* menus.
2. Open the file. Android asks whether the app you opened it with may install apps: allow it, and take it back in
   Android's settings afterwards if you like.
3. In ngfxe, choose a phone. The banner above the model's list offers ngfxe's registry of ready-made flash images: turn
   it on and pick one.

Android updates an app only with a file signed by the same key. To compare the key yourself, run
`apksigner verify --print-certs ngfxe-android.apk` (it comes with Android's build tools). The certificate is
[`release.pem`](../../deploy/android/release.pem), `CN=ngfxe`, and its SHA-256 is

```text
CE:4B:13:05:24:A3:D6:30:EF:08:DA:70:DF:A6:53:B3:92:E3:6E:C1:D8:DA:59:D9:B1:C8:41:9C:27:9F:DF:1F
```

- Updates: the app asks GitHub for a newer version at its start and once a day, sending only its name and version. A
  notice on Home then offers *Download*. Your browser gets the file: open it to install it over the app. Your phones
  stay. In the *Settings* menu, *Check now* asks at once and *Update check* turns the daily look off.
- Full screen: Android's bars are away. Swipe from an edge to see them for a moment, or turn *Full screen* off in the
  *View* menu.
- The screen stays on while a phone runs, until you haven't touched it for ten minutes.
- Back closes what is open in ngfxe, then puts the app away. The phone stops there and goes on when you come back.
- A call or an alarm of the device's own, its silent mode and pulled headphones hush the phone.
- Your phones are kept in the app. Uninstalling it deletes them, and Android's own backup doesn't have them: use
  *Export everything…* first ([keeping your phones](#keeping-your-phones)).
- Files: Android asks which file to open and where to save one. The app needs no right to your files.
- From another app, share a file to ngfxe or open it with ngfxe. A running phone gets it, as with *Install content…*. A
  flash image or an exported phone goes to *All phones*.
- Screenshots go to *Pictures/ngfxe*, where your gallery shows them.
- *Open folder* shows a phone's folder in Android's Files app, which also lists *ngfxe* in its menu. Copy or share files
  from there. Nothing can be changed or deleted in it.
- The device's camera can be the phone's. Android asks you the first time.
- The device's microphone can be the phone's. Android asks you for it too.
- *Phone content* shows and saves the phone's files, contacts, messages and calendar
  ([the phone's content](#the-phones-content)).
- The app also builds a flash image from Nokia's firmware files ([how](#building-a-phone-image-in-the-apps)).

## The web app

```sh
cargo xtask web          # the web build, into target/web; the first takes several minutes
npm run preview          # at the repository's root
```

Open `http://127.0.0.1:8431/app/` (the firmware studio is at `/studio/`).

Keep to that address. The browser keeps your phones per origin, so the preview sends `localhost` there and refuses
other host names.

| Variable | Does |
|---|---|
| `NGFXE_IMAGES_DIR=DIR` | serves a published images folder at `/images/` as the app's [registry](#registry) |
| `NGFXE_PREVIEW_PORT=N` | picks another port |
| `NGFXE_WEB_DIST=DIR` | picks another build |

A phone's internet beyond the operator (*Enable internet*) needs a gateway on port 8434:
[start one](self-hosting.md#a-gateway-beside-the-preview). Without it, the operator's own pages and multimedia
messages still work.

[Your data](#your-data) says what the web app sends, and how to keep your phones.

## The command line

The Windows download has it, as `ngfxe.exe` beside the desktop app: open a terminal in that folder. Elsewhere, build
it:

```sh
cargo build --release -p ngfxe-cli --features tiku,wd2,upp-omap1      # the program: target/release/ngfxe
```

Without the three features it lacks the 6230 (`tiku`), the 6600 and the 7610 (`wd2`), and the 9500 and the 7710
(`upp-omap1`).

`ngfxe run IMAGE` runs a phone with no window:

```sh
ngfxe run --flash IMAGE --steps 1.5G --screenshot idle.png
ngfxe run --flash IMAGE --steps 1.5G --sms-in 1000M:+15550001:hello --snapshot-out after.snap
ngfxe run --flash IMAGE --install game.jar game.jad tone.mid
```

- The image is a decrypted MCU image (the phone's main program alone) or a flash image, which `--flash IMAGE` also
  takes.
- A step is one tick of the phone's 26 MHz system clock ([time](../architecture/machine.md#time)): 26M steps are one
  second.
- `--json` writes the events as JSON lines.
- `--log LOG` writes a replay log, and `--replay LOG` runs it again. The log holds the session's options, the network's
  clock and time zone among them. A replay log the apps keep has your computer's, so look before you attach one to a
  bug report.

Other commands:

| Command | Does |
|---|---|
| `ngfxe identify IMAGE` | says what an image is |
| `ngfxe files list\|save\|export SOURCE` | a phone's photos, tones and other files, from its flash image, its phone instance's folder or an exported zip ([phone content](phone-content.md#without-the-app)) |
| `ngfxe factory`, `ngfxe library` | build flash images from your firmware ([the firmware you bring](#the-firmware-you-bring)) |
| `ngfxe images list\|fetch` | a registry's flash images ([registries](#registry)) |
| `ngfxe skin check\|pack\|unpack\|cutout\|import-svg\|export-svg` | skin packages ([adding a skin](adding-a-skin.md)) |
| `ngfxe bridge`, `ngfxe fbus`, `ngfxe irda` | PC tools ([PC tools](#pc-tools)) |

`ngfxe run --help` lists every option. [The flag reference](../reference/cli-flag-map.md) lists the session's
options.
[ngfxe-cli's README](../../src/emulator/apps/ngfxe-cli/README.md) has every command and the exit codes.

## Where things are kept

Environment variables say where the programs read and write:

| Variable | What | When unset |
|---|---|---|
| `NGFXE_FIRMWARES` | the data package installers | `_firmware/Nokia_DCT4_firmwares/` next to the checkout |
| `NGFXE_CORPUS` | the product files; decrypted images, if you keep them (the factory makes its own) | `ngfxe-corpus/` next to the checkout |
| `NGFXE_LIBRARY` | the library index | `ngfxe-library.tsv` beside the corpus folder |
| `NGFXE_CACHE` | the cache; the flash images are in its `dies/` | `%LOCALAPPDATA%\ngfxe`, `~/.cache/ngfxe`, `~/Library/Caches/ngfxe` |
| `NGFXE_IMAGE_SERVER` | the one registry asked: its index's or folder's URL, or a folder | the desktop app's registries; none for `ngfxe images` |
| `NGFXE_DESKTOP_DATA` | the desktop app's folders | the system's |
| `NGFXE_THREADS` | how many threads the desktop app runs a phone on: 1 or 2 | 2 where there are processor cores for it, else 1 |

`NGFXE_FIRMWARES`, `NGFXE_CORPUS` or `NGFXE_LIBRARY` set to something that does not exist is an error, never a
fallback. `NGFXE_CACHE` is never a fallback either. `ngfxe` and the desktop app make its folder when they write to it,
and `cargo xtask` refuses one that does not exist. The cache and a published folder are refused inside a git work tree.
`cargo xtask help` lists these variables and the developer commands' own.

## Common problems

| Problem | Cause |
|---|---|
| The build fails on long paths (Windows) | the linker fails on long paths (Windows' 260-character limit): keep `CARGO_TARGET_DIR` short |
| No pages, and no desktop app | `cargo xtask web` says *Node and npm are not installed here*: install Node.js |
| `npm run preview` says the port is in use | stop the other preview, or set `NGFXE_PREVIEW_PORT` (the phones kept on 8431 stay there) |
| The page has none of your phone instances | open the same origin: `127.0.0.1` and the same port |
| No internet beyond the operator | no gateway runs, or it runs for another page's origin; *Enable internet* says why |
| A call's first seconds are slow in the browser with the phone's own DSP code | the page is not cross-origin isolated: that needs HTTPS or `127.0.0.1`, and a proxy may strip the headers. *Help › About this phone* says which |
| The desktop app does not start | a message box says why, such as no WebView2 runtime |
| *ngfxe is already running*, but there is no window | it is still saving a phone, or it hangs: wait a moment, then end it in Task Manager |
