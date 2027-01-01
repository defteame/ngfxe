<!-- SPDX-License-Identifier: MPL-2.0 -->

# ngfxe-cli

`ngfxe`, the command line: the session driven headless, and the tools around it. Layer `apps`; it links no window or
audio crate ([the headless rule](../../../../docs/architecture/overview.md#headless-rule)). How to build and use it:
[the command line](../../../../docs/guide/running-ngfxe.md#the-command-line); every flag of
`ngfxe run`'s session: [the flag reference](../../../../docs/reference/cli-flag-map.md). Each command's `--help` says
the rest.

| Command | Does |
|---|---|
| `ngfxe run IMAGE [options]` | a headless run; events as text or JSON lines (`--json`); `--log LOG` writes a replay log and `--replay LOG` runs it again, its inputs checked by SHA-256 |
| `ngfxe identify IMAGE` | the image's identity and entry, with no machine; `--json` adds its board, its registered build and its DSP slots |
| `ngfxe files list\|save\|export SOURCE` | a phone's own files out of its flash image, its phone instance's folder or an exported zip, with no machine: listed (`--json`: an object a line, `ngfxe.files.entry/1`), saved into a folder, or exported whole with a README (`--zip`, `--kinds`); never over a file, never inside a git work tree; `--no-prebuilt` leaves out what came with the phone |
| `ngfxe board list` | every board, its parts and the firmware that may run on it |
| `ngfxe snapshot info\|sections\|diff\|media\|schema` | D4SN snapshot files: the header, the sections and each field's value, two files compared, the phone's flash image out of one, a snapshot's schema |
| `ngfxe trace replay\|diff` | an LST1 trace run again on the ARM core; the first difference of two DR4T or two LST1 traces |
| `ngfxe fbus identify\|phonebook\|write-phonebook\|sms\|conformance\|send --tcp ADDR` | a PC on the phone's FBUS cable (`--fbus-tcp`): gnokii's and Gammu's requests byte for byte (`--as gammu`), the Level 0-1 probes, one request of your own. Each leaves the phone ready for another tool |
| `ngfxe fbus reset --tcp ADDR` | makes the phone ready when a tool gets no answer: Gammu after gnokii, gnokii after Gammu, either after Nokia PC Suite left the cable a serial port |
| `ngfxe irda receive\|send --tcp ADDR` | a PC with infrared (`--ir-tcp`): keep what the phone pushes (`--out`, never inside a git work tree), or push a vCard or a picture to it |
| `ngfxe irda login --tcp ADDR` | the PC a 6600 looks for when its infrared is on: it logs in and says its services (`--hold S` keeps the line) |
| `ngfxe irda gateway --tcp ADDR [--phonet PORT] [--obex PORT] [--modem PORT]` | the phone's infrared for PC tools that have none, on ports of their own: Gammu (`connection = proxyphonet`), obexftp (`-n`), and a phone's modem for a terminal or a dialler |
| `ngfxe factory build [BUILD…]` | flash images into the cache (`NGFXE_CACHE`'s `dies/`) from this computer's library; `--no-product-file` from the installer alone; `--installer PATH [--pm FILE]` from your own files: an installer, an archive, a folder of a package's files, or one of those files (again for each further one, such as a version's second installer, or another phone's package that has its flash loader); `--variant` or `--language` another variant |
| `ngfxe factory variants\|list\|verify [BUILD…]` | a build's variants; what the cache holds and how it was made; each image against its pinned digest |
| `ngfxe factory publish --out DIR \| --s3 URL --index URL` | flash images for a registry: into a folder (never inside a git work tree) with their index ([`ngfxe.registry/1`](../../../../docs/formats/registry.md)) and the older manifest ([`ngfxe.images/1`](../../../../docs/formats/images-manifest.md)), or straight to an object store, its key from `NGFXE_S3_ACCESS_KEY_ID` and `NGFXE_S3_SECRET_ACCESS_KEY`, never a flag |
| `ngfxe factory presign --s3 PREFIX --out FILE` | presigned links for a machine without the key, which `publish --upload FILE` uploads through |
| `ngfxe library index\|check` | the firmware library index (`ngfxe-library.tsv` beside the corpus root, never in a git work tree) written, and which pinned files it locates |
| `ngfxe images list\|fetch [ID\|BUILD…]` | a registry's pre-built flash images (`--server URL\|DIR\|ngfxe`, else `NGFXE_IMAGE_SERVER`; `ngfxe` is ngfxe's public registry, its signature checked; no default), fetched, checked and stored where the factory puts them |
| `ngfxe scenario run\|record\|accept\|list\|compare` | the scenario tiers on the tested builds' flash images (`ngfxe-scenarios`) |
| `ngfxe skin check\|pack\|unpack\|cutout\|import-svg\|export-svg` | skin packages (`ngfxe.skin/5`): checked against the boards, packed (`--no-originals` for one that travels), unpacked, a picture cut out of its original by its recipe, a view's outlines read from or written as an SVG drawing |
| `ngfxe bridge [--allow-origin URL… [--only]] [--port N]` | a web page's host links (FBUS, IrDA) to a PC tool's TCP port on this computer, on loopback only ([PC tools](../../../../docs/guide/running-ngfxe.md#pc-tools)) |

`ngfxe run` also takes its own options (its `--help`'s *ngfxe* and *Install* groups): the replay log, JSON events,
installing content over the phone's own link ([content install](../../../../docs/architecture/apps.md#content-install)),
a canned or late internet ([the phone's internet](../../../../docs/architecture/apps.md#the-phones-internet)), multimedia
messages and Java apps over the air, accessories plugged in at a step, a push-to-talk link between two runs, the built-in
sounds' folder and where LLE mode's threads run. The MDI transcript (`--mdi-transcript`) holds SIM, text message and
call data, so it never goes in git.

Exit codes, for every command: 0 done, 1 a failure, 2 a malformed command line, 3 refused, unsupported or not found,
4 done in part, 5 cancelled, 6 a limit reached, 77 skipped for want of firmware.

`ngfxe_cli::main_with` is the whole program over a `Console`, which `tests/cli.rs` runs in process.
