<!-- SPDX-License-Identifier: MPL-2.0 -->

# ngfxe-host-fetch

The internet port's host side: it fetches pages for the emulated operator's gateway and relays the phone's own TCP
links and UDP flows. Layer `host-adapters`, std. The machine never touches the network
([the host boundary](../../../../../docs/architecture/overview.md#host-boundary)); this crate does, for `ngfxe run` and
the desktop's core. The hosted gateway (`ngfxe-gateway`) fetches by its plan and hosted policy.

- `Fetcher` (native): an HTTP client over modern TLS (`ureq`, rustls on ring, the platform's roots). It checks each
  redirect, bounds the body and the time, and sends the gateway's cookies only to the host asked, never back over
  plain `http`. It has no guard: it reaches what this computer's browser reaches.
- `Hosted`, `Guard`, `Lookup`, `Cached`, `plan`: the hosted policy. A server's fetches for visitors' phones reach the
  public internet only. The guard checks every address a name resolves to and connects only to those, so a name
  cannot be rebound past it. Each hop must pass `Hosted::hop` (http or https, the ports in `HOSTED_PORTS`).
- `Canned`: pages from a table or a folder (`ngfxe run --internet-from DIR`), with no network.
- `Port`: a thread pool a frontend asks and drains between slices.
- `relay` (native): the phone's own connections over this computer's sockets under the relay's rules, or echoed.

`ngfxe-gateway`'s `tests/client.rs` tests the hosted policy against a loopback server.

Design: [the phone's internet](../../../../../docs/architecture/apps.md#the-phones-internet).
