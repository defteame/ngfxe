<!-- SPDX-License-Identifier: MPL-2.0 -->

# ngfxe-app-model

The emulator apps' host-free model: a phone's options, configuration and folder, the store's layout, the key map and
the input rules, a running phone's commands, the install flow, the environment file and the feature flags. Layer
`app-lib`, host-free on every target: what a core knows and decides about a phone and the PC's keys before any machine
runs, whatever its host. The protocol (`ngfxe-app-proto`) is written over it; the shell, the session driver, the command
line (`--install`), the browser's PC module (`ngfxe-web-pc`) and xtask use it.

- `options`, `config`, `recent`: a phone's options and their checks, its configuration items (Live, On restart or
  Fixed: one table every page reads), the launcher's memory.
- `folder`, `store`, `travel`: a kept phone's folder, where both hosts keep things, and what of a folder goes into an
  export and stays out of an import.
- `keycode`, `keymap`, `ini`, `shortcuts`, `input`, `tap`: PC keys by their W3C `code` names, `keymap.ini`'s grammar
  (the built-in maps are this crate's `keymaps/keymap.ini` and `keymaps/keymap-web.ini`), the shortcuts, and the input
  rules (a held key is one press, every key lets go on blur).
- `typing`: a phone's keyboard, typed on by the character the PC's key makes, whatever the PC's layout.
- `pen`: a finger or a pen on a touch screen (a quick tap lasts until the phone has read it, a fast stroke goes in steps
  it takes).
- `command`: a running phone's commands, states and notices.
- `content`: the install queue's commands and view; with the feature `content`, the install flow itself, sans-IO:
  files planned on the build's content caps (`ngfxe-content`) and run as the virtual PC's jobs (`ngfxe-pc`), and the
  reads of personal data and the deletes of files between its items (`tasks`). The web core's machine module is built
  without it.
- `personal`, `files`: a running phone's contacts, messages, calendar and calls as a page asks for them and is told them;
  its files as a change names them.
- `internet`, `settings`, `gateway`, `mms`, `mail`, `ota`, `accessory`: the phone's internet and the operator's services
  as the apps word them, and the site's gateway as the web core asks it, kept graceful (`gateway::health`).
- `mailbox`: the phone's mailbox at the operator's mail service, as its folder keeps it.
- `threads`: how many threads a phone runs on, and why no more.
- `env`, `flags`: the app's environment file (`env.json`, `ngfxe.env/1`) and the feature flags' one registry
  ([the flags](../../../../../docs/reference/flags.md)).

The feature `ts` derives the TypeScript declarations `ngfxe-app-proto` generates.

Design: [the app's crates](../../../../../docs/architecture/apps.md#the-apps-crates) and
[feature flags](../../../../../docs/architecture/apps.md#feature-flags).
