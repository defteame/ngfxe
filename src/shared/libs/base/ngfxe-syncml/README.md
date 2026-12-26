<!-- SPDX-License-Identifier: MPL-2.0 -->

# ngfxe-syncml

SyncML 1.1, the service's side: a phone's Sync program keeps its contacts, its calendar, its tasks and its notes the
same as the service's. Layer `base`, `no_std`. It is free of what carries the messages: the emulated operator's server
takes them over HTTP (`ngfxe-ipnet`).

- `wbxml`, `tag`: the binary form of the messages (WAP-192), read into a tree and written, and SyncML's tags.
- `message`: a message's header and commands.
- `Service`: three stores and a session with one phone. `Service::answer` takes the phone's message and gives the
  answer.
  `Service::notify` writes the message that asks a phone for a session, where the service's side starts it.

The service takes any user name and password. An entry stays as the phone wrote it, a vCard 2.1, a vCalendar 1.0 or
a note's plain text. In a comparison of everything (a slow synchronisation) two contacts with the same name and first
number are one, two appointments with the same words and times, and two notes with the same text. The service's
description names the store of notes only to a phone that asks for its notes.

After a session that broke off, what a phone says it has may be less than it has. So nothing is deleted here because the
phone's list lacks it, and an entry that went to the phone without an answer isn't sent again until a person asks for it
(`Entry::sent`, `Service::send_unsure`). The same goes for a new entry where the phone says that it has more of them than
the service has ever heard of.

Left out: messages as text (the phones write WBXML), the phone's own description, filters, and SyncML's device
management.

## Sources

SyncML Representation Protocol, Sync Protocol, Meta Information and Device Information, version 1.1; WAP-192 (WBXML).
