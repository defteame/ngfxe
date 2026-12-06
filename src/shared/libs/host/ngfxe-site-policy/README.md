<!-- SPDX-License-Identifier: MPL-2.0 -->

# ngfxe-site-policy

The site's one header policy, as strings: the content security policy, cross-origin isolation's three headers and the
paths that carry one header more, written out as a static host's `_headers`, the local stack's nginx block and the
landing site's `_headers`; and the preview's and the bridge's ports. A host-free `std` library of the `host-services`
layer with no dependency, so every server of the page sends the same headers without linking the emulator. Read by
the bridge (`ngfxe-hostlink`, and `ngfxe bridge` in `ngfxe-cli`), xtask (`app render`, `web`, `app local-trial`,
`deploy check`) and the trials.

`cargo xtask gen ts` writes it as JSON for the pages' dev servers (`@ngfxe/host-web`'s `src/generated/site-policy.json`,
through `tests/site_policy.rs`). What a hosted site is served with:
[hosting ngfxe yourself](../../../../../docs/guide/self-hosting.md).
