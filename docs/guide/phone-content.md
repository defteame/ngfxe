<!-- SPDX-License-Identifier: MPL-2.0 -->

# Phone content

How to see what is on a phone, save or export it, and add or delete files. This page is for people who use the web
app, the desktop app, the Android app or the command line.

What a phone holds can be looked at and taken off it:

- its photos and videos, pictures, tones and recordings, music, Java apps, themes and messages;
- its contacts, calendar and calls.

*Phone content* shows them and saves the ones you choose. *Export all content…* takes them all at once. Files can be
added to a running phone, and deleted from it. All of this is in the web app, the desktop app and the Android app, for
the 6220, 6610i, 7250i, 5140, 3220, 6020, 3100 and 6230, for the 6230's memory card, for
[the 7610 and the 6600](#the-7610-and-the-6600), and for [the 9500 and the 7710](#the-9500-and-the-7710). The 8310 has
no files. While it runs, you can look at, save and export its
[contacts, messages, calendar and calls](#contacts-messages-calendar-and-calls). The 1600, the 2300 and the 1100 have no
files either, and give their own contacts alone.

On this page:

- [Opening it](#opening-it)
- [Looking and saving](#looking-and-saving)
- [Adding files, and deleting them](#adding-files-and-deleting-them)
- [The memory card](#the-memory-card)
- [The 7610 and the 6600](#the-7610-and-the-6600)
- [The 9500 and the 7710](#the-9500-and-the-7710)
- [Contacts, messages, calendar and calls](#contacts-messages-calendar-and-calls)
- [Export all content](#export-all-content)
- [Without the app](#without-the-app), on the command line

## Opening it

- Beside a running phone, *Phone content* is a section of its menu.
- For a phone that does not run, *Phone content…* is in its menu in *All phones*, but not for the 8310, the 1600, the
  2300 or the 1100. A phone that has never run shows the files of its flash image.

A running phone's files are read from its memory as ngfxe keeps it, about every ten seconds, so a new photo shows by
itself after a moment. *Refresh* reads them at once, and its tooltip says when they were last read.

## Looking and saving

The files are listed by kind, and under *All files* by the phone's own folders. *Apps and games* lists each Java app
once, by its own name and icon. An app's installer on the memory card is listed there too, as the file it is.

Open a picture to see it. Other kinds have no preview. Save the file to open it with a program of your own.

- The search finds any part of a name. In *All files* it looks in all the folders under the one you are in.
- The button beside it sorts the list by name, date or size, in *All files* by kind too. Choose the same again to turn
  it round, or *Default* for the list's own order.
- The same button has *From the camera* and *Received*, which show only those, and *Show pre-built content*. With
  that off, what came with the phone is in none of the lists, and the numbers beside the kinds leave it out too. What
  you saved in an app that came with it stays in *Apps and games*, as files.

The order and *Show pre-built content* hold for every list until you close *Phone content*.

To save:

- *Save* in a file's row or its preview saves that file.
- Tick several and *Save 3 files* saves them. With nothing ticked, *Save all* saves what the list shows, no more and no
  less.
- In *Apps and games*, *Save* takes all of an app's files: the app (`.jar`), its description (`.jad`) and what it
  saved.

In the desktop app and the Android app these buttons read *Save…*, *Save 3 files…* and *Save all…*.

In a browser the files are downloaded, several as one zip. The desktop app asks where they go, and starts at the folder
you last used for that phone. It never writes over a file: the second `Image001.jpg` becomes `Image001 (2).jpg`. There,
and in a zip, each file has the date the phone gave it.

The Android app asks where a file goes, or in which folder several go, with Android's own picker. It shows how far it
has come, and *Cancel* stops it: the files that are there by then stay. Android writes over no file in a folder either,
and gives a file the date it is saved. An export as one zip file has the phone's dates.

A saved file ends in what it is: `.jpg`, `.mid`, `.jar`. One of a kind ngfxe does not know gets `.bin` after its own
name, unless that already ends in something a computer takes for a picture, a sound, a video or plain data. Without an
ending, or with a number as its ending (`v1.2`), its name stays as it is.

The badges are information. Every file can be saved whatever badges it has, including files the phone itself does not
let you send on.

| Badge | Means |
|---|---|
| Pre-built | the phone came with it |
| Being written | the phone is still writing it: a save waits for it |
| May be cut short | the file stops before its end, as when the phone was stopped while it wrote |

## Adding files, and deleting them

Both need the phone to run, and are done as a PC does them: deleting over its cable, adding by cable or by infrared.
[The 7610 and the 6600](#the-7610-and-the-6600) do it in ways of their own, and so do
[the 9500 and the 7710](#the-9500-and-the-7710).

*Add files…* is at the top of *Phone content*, of its kinds except *Music*, and of a folder of the Gallery. It is the
same as *Install content…*. The files go through the same queue
([installing content](running-ngfxe.md#installing-content) lists the files a phone takes), each to where the phone keeps
its kind. In a folder of the Gallery, pictures and tones go into that folder. Files dropped on the page go the same way.

*Delete…* is in a file's row, in its preview and for the files you ticked. It deletes them from the phone, and asks
first. *Cancel* at the foot ends a delete: what was deleted by then stays deleted, and the list shows what is left.

- It deletes files in the Gallery's folders. The phone's own files, and one it is still writing, are left.
- *New folder…* in a folder of the Gallery makes one there, and *Delete…* beside such a folder deletes it with all there
  is in it. The folders the phone came with can't be deleted.
- On the 6220, the 6610i, the 7250i and the 3100, *Delete…* also deletes games and applications, the pre-built ones
  too. An app goes with everything it saved.
- The 5140, the 3220 and the 6020 keep a list of their apps that only the phone can change. Delete an app there in
  the phone's own menu.

Snapshots taken before still hold a deleted file, and it can still be recovered from the phone's memory.

## Contacts, messages, calendar and calls

These are read over the phone's cable, as a PC reads them, so the phone has to run. It runs slower while it is read,
and *Cancel* ends the read. Nothing on the phone changes: a message you have not opened stays unread.

A phone that has just started takes up to some ten seconds to get to its SIM card, where it keeps most texts. A list
waits for that. Without a card, or before its PIN is given, you get what the phone itself keeps, and the list says so.

The 1600, the 2300 and the 1100 give a PC the phone's own contacts alone. The contacts on the SIM card, the calls, the
messages and the calendar stay on the phone, so *Phone content* and an export have only *Contacts* there, and say so. An
export's end also says that the SIM card's contacts aren't in it. The 1600's contacts are read from its memory, not over
its cable, because that question can restart a 1600.

Contacts are saved as a vCard and a table, a conversation as a page to read, and the calendar as an iCalendar file.

*Templates*, under the conversations, are the texts and pictures the phone keeps to begin a message with: those it
came with, which are pre-built content, and your own. They are not counted as messages.

Multimedia messages are read with the files, so a phone that does not run shows them too. Each part of one, a picture
or a text, is a file you can look at and save.

## The memory card

The 6230, the 7610, the 6600, the 9500 and the 7710 have a slot for a memory card. A new phone instance starts with an
empty card of 32 MB, as the phone came; its *Configuration* has a *Memory card* row to choose another, or none. A card with files you choose
there is the smallest of 32, 64 or 128 MB that holds them. *Memory card…*, in the phone's menu in *All phones*, under
*Actions* of a running phone and as *Change…* in that row, shows the card that is in and puts another in:

- an empty card, or a new one with files or a folder you choose on it, of 32, 64 or 128 MB;
- the image of a real card, as a card reader makes one (`.img`);
- the card you took out last.

The card lies under the phone's battery, so a running phone is switched off and on again when you change it, once it has
finished writing to its memory. One that still writes after a minute of its time is left on: end what it is doing, such as
a recording, or switch it off with its power key, then try again.

*Take out* keeps the card, to be put back. There is room for one: where another would take its place, you are asked first.
*Save card image* gives the card as a plain image that a card reader writes to a real one. *Reset to factory state* leaves
the card in.

A snapshot takes the card back with the phone: a phone started from one has the card as it was then. The card as it is now is kept
as the one you took out, so if you already have one taken out, you are asked to take this one out first. A phone started from a
snapshot that had no card has none in until it is next started without a snapshot.

What is on the card is in *Phone content*, in the folder *Memory card* beside the phone memory's folders, and goes into an
export. Its row says how full the card is (*3.1 MB of 32 MB used*), and a file on the card says so in its kind's list.
*All files* also says how much room the phone's memory has left. The phone opens pictures, plays music and video clips from
the card, and its own *Move* puts files on it. The 6230 does not install Java apps from a card.

If the phone's own memory can't be read, *Phone content* says why and still lists the card. An export then has the card's
files alone, and its README says so.

*Add files…* in a folder of the card puts the files there as a card reader does: a file beside one of its name gets a
number, and nothing on the card is written over. A phone that does not run gets them at once; a running phone is switched
off, the files are put on the card, and the phone starts again, and you are asked first. *Delete…* deletes a card's files
the same way while the phone is off, and a running 6230's over its cable.

*New folder…* in a folder of the card makes one there, and *Delete…* beside a folder of the card deletes it with all
there is in it. A running phone is switched off for either and starts again, and you are asked first. The folders the
phones keep their own system files in on the card have no *Delete…*.

## The 7610 and the 6600

### A 7610 that runs

Its files are changed over its USB cable, with the phone on. The cable goes in for it and comes out again after.

- *Add files…* puts a file where the phone keeps its kind, on the memory card if one is in and has room, else in the
  phone's memory. An app is opened on the phone, which asks you whether to install it.
- In *All files* you can add files to a folder, make one with *New folder…*, and delete files and folders with *Delete…*:
  in the folder *Nokia* of *Phone memory (C:)*, which has everything of yours, and on the memory card.
- *Nokia* and the folders in it that the phone keeps for each kind (*Images*, *Sounds*, *Videos*, *Games*, *Installs* and
  *Others*) can't be deleted. Everything else in the phone's memory is the phone's own: you can save it, not change it.

### A 6600, and a 7610 that is off

They take files on their memory card alone.

*Add files…* is at the top of *Phone content*, of every kind, of *All files* and of the memory card's folders, and among
the phone's *Actions*. It takes any file, and so does the page when you drop files on it. The card lies under the
phone's battery: a running phone is switched off, the files are put on the card, and the phone starts again. You are
asked first.

- Pictures go into the card's folder *Images*, sounds into *Sound clips* and videos into *Video clips*. Everything else
  goes to the top of the card. In a folder of the card, files go into that folder.
- To install a Java app (`.jar`) or a Symbian app (`.sis`), add it, then open it on the phone:
  *Menu › Tools › File mngr.*, then press right to reach the memory card. *Phone content* tells you so after you add one.
- Send apps to the 6600 over Bluetooth instead. An app installed from the memory card can show a number and a stand-in
  picture in the menu until the phone is restarted. *Phone content* says this too when you add an app. An install from
  the card can also break off without a message, and the app is then not in the menu. Turn Bluetooth on in the running
  phone (*Menu › Connect. › Bluetooth*) and choose *Install content…*
  ([installing content](running-ngfxe.md#installing-content)). At "1 new message" press *Exit*, then open the message in
  *Messaging › Inbox*.
- With no card in the phone, *Add files…* says so and offers *Memory card…*.
- *Delete…* deletes the files of the card, with the phone switched off for it, several in one go. To delete files in the
  6600's own memory, use the phone's own menus; those in the 7610's can be deleted while it runs.

### Their drives, contacts and messages

*All files* has every file of these phones, the system's and the hidden ones too, on the drives the phone knows them by:
*Phone memory (C:)*, *Memory card (E:)* and *Built-in files (Z:)*, its ROM, which counts as pre-built content. Each can
be saved, and a folder or a drive as a whole with its folders. D: is the phone's working memory and is not listed.
Programs on Z: are saved as they are in the ROM. Some system files hold saved passwords, so do not pass them on. The
kinds have your own files and leave out the system's. *Export all content…* has the drives too, as *File system*.

The contacts and the messages, the phone's own and those on its SIM card, the calendar with the to-do list and the notes,
and the lists of missed, received and dialled calls are shown whether it runs or not. The messages are those that came,
those you sent, your drafts and the templates, the multimedia messages with their parts among them. Of a contact its
birthday and a label you gave a number are left out.

## The 9500 and the 7710

*Phone content* works on them as on [the 7610](#the-7610-and-the-6600), while the phone runs and while it is off. What
differs:

- In the phone's memory, everything of yours is in the folder *My files* of *Phone memory (C:)*, which the 7710 calls
  *Mydocs* there. It can't be deleted, nor can the folders in it that the phone keeps for each kind (*Images*, *Sound
  clips*, *Video clips* and *Downloaded*).
- The memory card is *Memory card (D:)*. Its folder for sounds is *Sounds* and the one for videos *Videos*, as the phone
  shows them.
- An app goes into the phone's memory, not onto the card. It is opened on the phone, which asks you whether to install it.
- The 9500 shows the times in its calendar by the city it is at home in, and so does *Phone content*.
- The 9500 has some 130 of its built-in files twice, for English and for Dutch. *Built-in files (Z:)* has the English
  ones, also when you set the phone to Dutch.
- The phone makes its drive C: at its first start. Until then *Phone content* has its built-in files alone, and says so.

## Export all content

To export:

1. Choose *Export all content…*, at the top of *Phone content* or in the phone's menu in *All phones*.
2. Untick what you do not want. *Include pre-built content* is on at first, whatever the lists show. Without it Z: is
   left out.
3. Choose *Export* (*Export…* in the desktop app and the Android app). A running phone's contacts, messages, calendar and calls are read
   first; the 7610's and the 6600's come with their files.

A browser downloads one zip. The desktop app and the Android app make a new folder where you say, or a zip with *As one
zip file*.

| In the export | Is |
|---|---|
| `Gallery/` | the phone's Gallery, in the phone's own folders |
| `Memory card/` | what is on the memory card, in its own folders |
| `Apps and games/` | the Java apps, each in a folder by its name |
| `Other files/` | everything else the phone keeps as a file |
| `Contacts.vcf`, `Contacts.csv` | the contacts, for an address book and as a table |
| `Calendar.ics`, `Notes/` | the calendar and the to-do list, and each note as a text |
| `Messages/` | the text messages and the templates as a page and a table, and each multimedia message in a folder of its own |
| `Calls/Calls.csv` | the calls |
| `File system/` | the drives of the 7610, the 6600, the 9500 and the 7710 with every file, the system's too, in a folder by each drive's letter: `C/`, `Z/`, and `E/` or `D/` for the memory card |
| `README.txt` | what is here, and what is not |

Notes:

- An export holds other people's names and numbers. Think before you pass it on.
- An export of the 8310 has only its contacts, text messages, calendar, to-do list and calls, and one of the 1600, the
  2300 or the 1100 only the phone's own contacts.
- With *File system* your own files are in an export twice: by their kinds, and in their places on the drives. System
  files may hold saved passwords. Untick it before you pass an export on.
- Settings and profiles, voice tags, the wallet, bookmarks and composed tunes are only in `File system/`, in the
  phone's own formats. An export of another phone does not have them.

*Export all content…* is not *Export phone instance…*, which saves the whole phone for ngfxe to take back
([keeping your phones](running-ngfxe.md#keeping-your-phones)). Before you give that zip to someone else, tick
*Leave out snapshots, replays, screenshots, captured sounds, sent multimedia messages and e-mails*. Snapshots and
replays keep files deleted since. Files deleted on the phone can still be recovered from its memory and its memory card, which are always in the zip.

## Without the app

`ngfxe files` does the same with no phone running, from a flash image, a phone instance's folder, an exported phone
instance's zip or a memory card's file or image. It has the files and the multimedia messages, not the contacts, text messages, calendar and calls.
[The command line](running-ngfxe.md#the-command-line) says where to get `ngfxe`.

```sh
ngfxe files list SOURCE                                  # --json for one object a line
ngfxe files save SOURCE Image001.jpg "Gallery/Tones" --out photos
ngfxe files export SOURCE --out exports --zip            # --kinds photos,sounds for some, file-system for the drives
```

`ngfxe card new CARD.mmc FILES…` makes a memory card with files and folders on it, and `ngfxe card image CARD.mmc CARD.img` writes
one as a plain image. `ngfxe card add CARD.mmc --into "Music files" FILES…` puts files on a card there is, and
`ngfxe card delete CARD.mmc "Music files/Song.mp3"` deletes one, as a card reader does. `ngfxe run --flash PHONE.nor` has the card `PHONE.mmc` beside it in ([memory cards](../formats/memory-card.md)).

`--no-prebuilt` leaves out what came with the phone. For a flash image, `--made-from IMAGE` names the one the phone was
made from. Of a die from `ngfxe factory build` (its `stamp.json` beside it), every file came with the phone until it is
changed. Of any other image, such as a used phone's, all but the camera's pictures, the recordings and the received
files came with it.
