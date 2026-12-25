<!-- SPDX-License-Identifier: MPL-2.0 -->

# ngfxe-media

What a phone's file is, whether it is whole, and what it is called on a person's computer, decided in one place for both
tracks. A `no_std` library of the `base` layer, used by `ngfxe-fw-media` (a phone's files), `ngfxe-content` (what a person
drops onto the phone), `ngfxe-fw-vfs` (the tools' output paths) and `ngfxe-ipnet` (the operator's messages).

- `kind`: a file's kind from its bytes. A store's type id, or the name's extension, speaks only where the bytes cannot.
- `header`: picture and MIDI headers, read with every offset bounded; ringing-tone and AMR marks.
- `manifest`: a JAR's manifest and a JAD.
- `symbian`: a Symbian app's name, by its installation file (`.sis`).
- `whole`: whether a file reaches the end its format declares.
- `names`: names that are safe on every computer, for saved files, folders and archives, and names as they are shown.
- `limits`: what a preview's decoder may spend on one file.
- `mail`: an e-mail's MIME message written from a text and files, and read back.
- `mms`, `wsp`: a multimedia message's PDU read and written (the phones keep a received message as one), and the WSP
  encodings it shares with the operator's gateway.

The phones' stores give each file a type id, but not a dependable one: ringing tones stored as MIDI hold AMR, and
pictures stored as GIF hold JPEG. So the bytes decide.

Nothing here decodes a picture or a sound, and nothing refuses a file for what it is.
