<!-- SPDX-License-Identifier: MPL-2.0 -->

# ngfxe-web-pc

The browser's virtual PC: the install flow, the reads of personal data and the PC's engines as a WebAssembly module of
its own (`ngfxe_web_pc_bg.wasm`), beside the web core's and outside the machine module and its budget. Layer `apps`. The
machine module lends it the phone's cable (`ngfxe_hostlink::PcCable`); once a slice the worker passes it what the cable
saw and takes back what the PC writes, on the machine's guest time.

- The work is the app model's (`ngfxe_app_model::content::module`, which the desktop's core runs natively): the install
  flow over the build's content caps, the lists of the phone's contacts, messages, calendar and calls between its items,
  and `ngfxe-pc`'s engines, one per link.
- `web` (wasm32): `VirtualPc`, with `add` (files dropped or picked), `command`, `exchange` (a slice's bytes both ways)
  and `view` (the install queue for the page); `read_personal`, `stop_personal`, `personal` (how far each list is) and
  `personal_found` (the lists read); `delete_files`, `stop_delete`, `deleting` and `deleted`; `make_folder` and `folders_made`; `synchronise`, `stop_synchronise` and
  `synchronised` (how it goes); `received` (the files the phone sent, kept here until they are cleared), `received_file`,
  `received_download` and `clear_received`; `headset` (a headset beside a phone with Bluetooth comes, goes, or has its
  button pressed) and `headset_view` (how it stands).

`@ngfxe/core`'s content layer (`src/content/`) loads the module the first time a page installs something or reads
personal data, or a phone that sends files to a PC opens its infrared or Bluetooth; any other page never downloads it.
Its graph holds no session and no machine; `cargo xtask web` builds it against its own budget.

Design: [content install](../../../../docs/architecture/apps.md#content-install).
