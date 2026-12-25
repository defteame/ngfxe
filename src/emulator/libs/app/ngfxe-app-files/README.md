<!-- SPDX-License-Identifier: MPL-2.0 -->

# ngfxe-app-files

A phone's own files for the apps: their kinds, when a running phone's file can be taken, saves and *Export
all content…*. Layer `app-lib`; host-free, the same in the browser's files worker (`ngfxe-web-files`), the desktop's files
helper (`ngfxe-app-driver`) and the command line.

- `reader`: one phone's files, followed (`Reader`): its flash whole, then the blocks that change while it runs; the
  listing the page shows; a file's bytes. The stability rule is here: a running phone's file is taken once nothing of it
  changed for seven seconds of the phone's own time.
- `drives`: the drives of a Series 60 phone whole, the system's files too: a line of the listing each, and a list the page
  asks for.
- `messages`: the multimedia messages of the phone's own store: who each is from, its subject, and its parts, each a file
  of its own.
- `places`: what the phone's folders are for (the camera's, the received files', the Gallery, the Java apps, the message
  store) and their names for a person.
- `batch`: the files a save or *Export all content…* takes, each with a safe name free of the others', the files the phone
  is still writing waited for, the personal data the page read (`ngfxe_media::personal`'s files), and the README.
- `native` (feature `native`): a batch on a person's disk (`disk`: never over a file, the phone's dates kept), and the
  desktop's files helper (`helper`) with what it is asked and answers over its pipes (`wire`).

The readers of the phones' stores are the firmware tools'; nothing here reads a format. Everything listed can be saved:
the marks (pre-built, forward-locked) are information.

Design: [a phone's files](../../../../../docs/architecture/apps.md#a-phones-files).
