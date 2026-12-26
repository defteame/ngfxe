<!-- SPDX-License-Identifier: MPL-2.0 -->

# ngfxe-syncml

SyncML 1.1, the service's side: a phone's Sync program keeps its contacts, its calendar and its tasks the same as the
service's. Layer `base`, `no_std`. It is free of what carries the messages: the emulated operator's server takes them
over HTTP (`ngfxe-ipnet`).

- `wbxml`, `tag`: the binary form of the messages (WAP-192), read into a tree and written, and SyncML's tags.
- `message`: a message's header and commands.
- `Service`: two stores and a session with one phone. `Service::answer` takes the phone's message and gives the answer.
  `Service::notify` writes the message that asks a phone for a session, where the service's side starts it.

The service takes any user name and password. An entry stays as the phone wrote it, a vCard 2.1 or a vCalendar 1.0. In
a comparison of everything (a slow synchronisation) two contacts with the same name and first number are one, and two
appointments with the same words and times.

Left out: messages as text (the phones write WBXML), the phone's own description, filters, and SyncML's device
management.

## Sources

SyncML Representation Protocol, Sync Protocol, Meta Information and Device Information, version 1.1; WAP-192 (WBXML).
