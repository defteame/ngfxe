<!-- SPDX-License-Identifier: MPL-2.0 -->

# ngfxe-net-vocab

The network's words both the machine and its hosts keep: the `--net` options' choices and names, the relay's rules and
limits, the internet port's bound, methods and failures, the push-to-talk link's wire facts, the hosted gateway's routes
and wire versions, the bands' carriers, the parts of a text, what a service message, a cell broadcast and a special text
hold, a position request's notice. Layer `base`, `no_std`, no allocation. The machine's side of the network and a host's
side sit in layers that may not name each other (as do the radio and the RF part, which both keep the bands), so a fact
both keep is here, once ([the copy rule](../../../../../docs/architecture/overview.md#copy-rule)). Only `ngfxe-emu-core`
and `ngfxe-emu-proto` use it, and each re-exports it for everything else.

- `net_options`: the cell's choices (the internet, the content, the far end's speech, a call's codec, the PDCH's coding
  scheme) and `--settings-in`'s formats, with their names; serde's derives behind the `serde` feature.
- `relay`: what a phone's own connection may reach, how much a link carries, why a link ended.
- `band`: each band's channel numbers (ARFCNs, 45.005 §2) in runs.
- `internet`: a page's bound, a request's method, why the host has no page.
- `poc`: the push-to-talk link's frame types and bounds.
- `position`: what a phone does with its user when somebody asks where it is.
- `gateway`: the hosted gateway's routes and wire versions.
- `sms`: the alphabets of a short message, how many messages a text takes, and where it is cut.
- `broadcast`: what a cell broadcast holds, a topic, a language and a text, and the pages it goes in.
- `smart`: what a special text holds, a card, an entry, a tone, a logo, a picture message or a bookmark, and its port.
- `push`: what a service message holds, a page's address and a text, and how long the two may be.

Time limits stay with each side's clock: guest milliseconds in the framework, host seconds in the protocol.
