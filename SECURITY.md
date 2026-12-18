<!-- SPDX-License-Identifier: MPL-2.0 -->

# Security

## Reporting a vulnerability

Report a vulnerability privately, through GitHub's private vulnerability reporting on this repository
(*Security › Report a vulnerability*), not in a public issue: what is affected, how to reproduce it, and what it lets
an attacker do. You will get an answer there. The fix is released, and credited if you wish, once it is ready.

Never attach these to a report:

- firmware;
- a flash image;
- an exported phone instance;
- an export of a phone's files, contacts or messages;
- a snapshot;
- a replay log.

Describe the input instead, or give a small synthetic one.

## What is in scope

- The emulator and the firmware tools read untrusted files (firmware packages, flash images, snapshots, replay
  logs, skins, content). A file that crashes the host process, reaches outside the emulated phone or runs code on the
  host is a vulnerability. A firmware misbehaving *inside* the emulated phone is not.
- The web app keeps each person's phones in that browser's storage, per origin. Anything that leaks one origin's
  phones to another, or lets a page or a skin run script it should not, is in scope.
- The gateway (`ngfxe-gateway`) carries the emulated phones' traffic for a hosted site. It must reach only public
  addresses, never the host's own network, and keep to its limits. A way around them is in scope.
- The deployment files (`deploy/`): a default that exposes more than it says.

Out of scope: the emulated phones' own firmware and its weaknesses, which are part of what is being preserved, and the
security mechanisms of the phones themselves. The firmware's flash ciphers are implemented for interoperability, so
the tools can read the images people bring. A weakness in them is not a vulnerability in ngfxe.

## Takedown requests

- A skin's picture, an archived file (the software Nokia's covers and shells brought into the phones) or a phone's
  picture in the product catalog is in [ngfxe-assets](https://github.com/defteame/ngfxe-assets), with its attribution
  and a notice. Use that repository's Takedown request issue form, naming the file's path or its entry of
  `ATTRIBUTION.yaml`. The file is removed from the default branch at once, and no release from the next one on ships it.
  A catalog picture's record in this repository goes with it, and the picture is also purged from the assets'
  history on request. The request is answered in the issue.
- A pre-built flash image that the hosted site's registry offers is Nokia's firmware, offered for use with ngfxe. Use
  this repository's Takedown request issue form, naming the phone and its firmware's version. The image is taken off
  the site, and the request is answered.

## Supported versions

Fixes go into `main` and the next release. Older releases are not patched.
