<!-- SPDX-License-Identifier: MPL-2.0 -->

# Hosting

The server side of a hosted site: the gateway (`apps/ngfxe-gateway`), through which the web phone's internet goes. The
app itself is static files. The gateway builds on two of the emulator's libraries: the session protocol
(`ngfxe-emu-proto`: a `NetRequest` and its `NetAnswer`, as the web core encodes them) and the internet port's host side
(`ngfxe-host-fetch`: the desktop's fetcher, under the hosted policy). The ways to run a site are in `deploy/`; how to
host one: [hosting ngfxe yourself](../../docs/guide/self-hosting.md).
