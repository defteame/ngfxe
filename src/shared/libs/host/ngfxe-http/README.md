<!-- SPDX-License-Identifier: MPL-2.0 -->

# ngfxe-http

The HTTPS clients' common setup: the certificates the platform trusts, rustls on ring over them, an agent of a caller's
timeouts, User-Agent, redirects and proxy rule, a body read whole up to a size, and a retry over a caller's transient errors. A native-only
`host-services` library over `ureq`, used by `ngfxe-images`, `ngfxe-update`, `ngfxe-host-fetch` and the gateway; the
crate docs list its parts.

No root list is bundled: where the platform's store cannot be read, an HTTPS server is refused, never trusted blindly.
