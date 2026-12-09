<!-- SPDX-License-Identifier: MPL-2.0 -->

# Phone content

What a phone holds can be looked at and taken off it: its photos and videos, pictures, tones and recordings, music, Java
apps, themes and messages, and its contacts, calendar and calls. *Phone content* shows them and saves the ones you
choose. *Export all content…* takes them all at once. Files can be added to a running phone, and deleted from it. All of
this is in the web app and the desktop app, for the 6220, 6610i, 7250i, 5140 and 3220.

## Opening it

- Beside a running phone, *Phone content* is a section of its menu.
- For a phone that does not run, *Phone content…* is in its menu on Home. A phone that has never run shows the files of
  its flash image.

A running phone's files are read from its memory as ngfxe keeps it, about every ten seconds, so a new photo shows by
itself after a moment. *Refresh* reads them at once, and its tooltip says when they were last read.

## Looking and saving

The files are listed by kind, and under *All files* by the phone's own folders. Open a picture to see it. Other kinds have
no preview: save the file to open it with a program of your own. *Apps and games* lists each Java app once, by its own name
and icon. *Save* there takes all of its files: the app (`.jar`), its description (`.jad`) and what it saved.

- The search finds any part of a name. In *All files* it looks in all the folders under the one you are in.
- The button beside it sorts the list by name, date or size, in *All files* by kind too. Choose the same again to turn it
  round, or *Default* for the list's own order.
- The same button has *From the camera* and *Received*, which show only those, and *Show pre-built content*. Off, what came
  with the phone is in none of the lists, and the numbers beside the kinds leave it out too.

The order and *Show pre-built content* hold for every list until you close *Phone content*.

To save:

- *Save* in a file's row or its preview saves that file.
- Tick several and *Save 3 files* saves them. With nothing ticked, *Save all* saves what the list shows, no more and no
  less.

In a browser the files are downloaded, several as one zip. The desktop app asks where they go, and starts at the folder
you last used for that phone. It never writes over a file: the second `Image001.jpg` becomes `Image001 (2).jpg`. There,
and in a zip, each file has the date the phone gave it.

A saved file ends in what it is: `.jpg`, `.mid`, `.jar`. One of a kind ngfxe does not know gets `.bin` after its own name,
unless that already ends in something a computer takes for a picture, a sound or plain data.

The badges are information; every file can be saved whatever it has, the ones the phone itself does not let you send on
among them.

| Badge | Means |
|---|---|
| Pre-built | the phone came with it |
| Being written | the phone is still writing it: a save waits for it |
| May be cut short | the file stops before its end, as when the phone was stopped while it wrote |

## Adding files, and deleting them

Both need the phone to run, and are done over its cable, as a PC does them.

- *Add files…* is at the top of *Phone content* and of its kinds. It is the same as *Install content…*: the files go
  through the same queue ([installing content](running-ngfxe.md#installing-content)), each to where the phone keeps its
  kind. In a folder of the Gallery they go into that folder. Files dropped on the page go the same way.
- *Delete…*, in a file's row, in its preview and for the files you ticked, deletes them from the phone, and asks first. It
  deletes files in the Gallery's folders. The phone's own files, and one it is still writing, are left. Snapshots taken
  before still hold a deleted file, and it can still be recovered from the phone's memory.
- On the 6220, the 6610i and the 7250i, *Delete…* also deletes games and applications, the pre-built ones too. An app goes
  with everything it saved. The 5140 and the 3220 keep a list of their apps that only the phone can change: delete an app
  there in the phone's own menu.

## Contacts, messages, calendar and calls

These are read over the phone's cable, as a PC reads them, so the phone has to run. It runs slower while it is read, and
*Stop* ends the read. Nothing on the phone changes: a message you have not opened stays unread. Contacts are saved as a
vCard and a table, a conversation as a page to read, and the calendar as an iCalendar file.

A phone that has just started takes some ten seconds to get to its SIM card, where it keeps most texts. A list waits for
that. Without a card, or before its PIN is given, you get what the phone itself keeps, and the list says so.

*Templates*, under the conversations, are the texts and pictures the phone keeps to begin a message with: those it came
with, which are pre-built content, and your own. They are not counted as messages.

Multimedia messages are read with the files, so a phone that does not run shows them too. Each part of one, a picture or a
text, is a file you can look at and save.

## Export all content

*Export all content…* is at the top of *Phone content* and in the phone's menu on Home. Untick what you do not want, then
*Export*. *Include pre-built content* is on at first, whatever the lists show. A running phone's contacts, messages,
calendar and calls are read first. A browser downloads one zip. The desktop app makes a new folder where you say, or a
zip with *As one zip file*.

| In the export | Is |
|---|---|
| `Gallery/` | the phone's Gallery, in the phone's own folders |
| `Apps and games/` | the Java apps, each in a folder by its name |
| `Other files/` | everything else the phone keeps as a file |
| `Contacts.vcf`, `Contacts.csv` | the contacts, for an address book and as a table |
| `Calendar.ics`, `Notes/` | the calendar and the to-do list, and each note as a text |
| `Messages/` | the text messages and the templates as a page and a table, and each multimedia message in a folder of its own |
| `Calls/Calls.csv` | the calls |
| `README.txt` | what is here, and what is not |

An export holds other people's names and numbers: think before you pass it on. Settings and profiles, voice tags, the
wallet, bookmarks and composed tunes are not in it.

This is not *Export phone instance…*, which saves the whole phone for ngfxe to take back
([running ngfxe](running-ngfxe.md)). Before you give that zip to someone else, tick *Leave out snapshots, replays,
screenshots, captured sounds and sent multimedia messages*: snapshots and replays keep files deleted since. Files deleted
on the phone can still be recovered from its memory, which is always in the zip.

## Without the app

`ngfxe files` does the same with no phone running, from a flash image, a phone instance's folder or an exported phone
instance's zip. It has the files and the multimedia messages, not the contacts, text messages, calendar and calls.

```sh
ngfxe files list SOURCE                                  # --json for one object a line
ngfxe files save SOURCE Image001.jpg "Gallery/Tones" --out photos
ngfxe files export SOURCE --out exports --zip            # --kinds photos,sounds for some
```

`--no-prebuilt` leaves out what came with the phone; for a flash image, `--made-from IMAGE` names the one the phone was
made from.
