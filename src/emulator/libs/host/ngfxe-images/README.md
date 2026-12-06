<!-- SPDX-License-Identifier: MPL-2.0 -->

# ngfxe-images

Pre-built flash images (dies), the read side: the `ngfxe.images/1` manifest, gzip and SHA-256 checks, the offer's
model, and fetching into the die cache where the factory would put the die, so a person can run a phone without
building it. Layer `host-adapters`: natively it touches the network and files; its pure half builds for wasm.

- `manifest`, `gzip`, `verify`: the manifest
  ([the format](../../../../../docs/formats/images-manifest.md#the-manifest)), the published gzip member, and every
  check made before anything uses what came down.
- `cache`, `listing`, `offer`: the die cache's layout, what a source offers (a registry index or a manifest), and the
  offer every frontend shows, per model and hardware revision.
- `source`, `net`, `store` (native only): where the index or manifest is (an `http(s)://` URL or a folder), the HTTP
  client (timeouts, resumable downloads, progress, cancel), and the die cache on disk.

The library has no built-in registry; each frontend names its own:

- the command line: none unless one is named (`--server`, where `ngfxe` names ngfxe's public registry, or
  `NGFXE_IMAGE_SERVER`);
- the desktop app: ngfxe's registry, off until the person turns it on, and the registries they add;
- the web app: the registry its environment file names (ngfxe's public registry when the file has no `registry`, none
  when it is `null`);
- `@ngfxe/core`, given none: its page's own origin's `/images/`.

Design: [registries](../../../../../docs/architecture/registry.md).
