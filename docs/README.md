<!-- SPDX-License-Identifier: MPL-2.0 -->

# Documentation

Where to start. Each crate's `README.md` and its rustdoc (`cargo doc --open`) hold the detail these pages leave out.

| To … | Read |
|---|---|
| run ngfxe | [running ngfxe](guide/running-ngfxe.md); to serve it to others, [hosting ngfxe yourself](guide/self-hosting.md) |
| know what works | [what runs today](../README.md#what-runs-today), [the phones](reference/phones.md) feature by feature, then [the known limitations](reference/known-limitations.md) |
| understand the design | [the architecture overview](architecture/overview.md), then your area's page |
| contribute | [the contributor guide](../CONTRIBUTING.md), then [adding a phone](guide/adding-a-phone.md), [a processor](guide/adding-a-processor.md) or [a skin](guide/adding-a-skin.md) |
| read or write a file ngfxe uses | [the formats](#formats) |
| know why something is so | [the decisions](decisions.md) |

## Architecture

- [Overview](architecture/overview.md): the products, the layers and their rules, one phone run, the words.
- [The machine](architecture/machine.md): nodes, time and the step, effects and ports, state and saves, run-ahead.
- [Processors and the DSP](architecture/processors-and-dsp.md): the ARM core, the translator, the Lead3, LLE and HLE.
- [Phones as data](architecture/phones-as-data.md): families, descriptors, products, builds and dies, the product
  catalog.
- [Hardware coverage](architecture/hardware-coverage.md): how far the emulator covers each family, node and part the
  product catalog lists; the families [`upp`](architecture/families/upp.md) and [`tiku`](architecture/families/tiku.md).
- [The apps](architecture/apps.md): the command line, the web and desktop apps, skins, content, host links, the
  internet, the studio.
- [The UI](architecture/ui.md): the design system the apps' pages share, its tokens, its densities and its rules.
- [Registries](architecture/registry.md): where the apps' downloads come from, and how they are trusted.
- [The layout](architecture/repo-layout.md): every folder and crate.

## Guides

- [Running ngfxe](guide/running-ngfxe.md) · [Phone content](guide/phone-content.md) ·
  [Hosting ngfxe yourself](guide/self-hosting.md) ·
  [Adding a phone](guide/adding-a-phone.md) · [Adding a processor](guide/adding-a-processor.md) ·
  [Adding a skin](guide/adding-a-skin.md) · [The skin editor](guide/skin-editor.md) ·
  [Releasing ngfxe](guide/releasing.md)

## Formats

- [Registries](formats/registry.md): the index the apps download from, its flash images, parts and signature.
- [Skin packages](formats/skin.md): how a phone is shown, field by field, with its JSON Schema.
- [The registry's flash images](formats/images-manifest.md): the older manifest of flash images, and how one is
  published, fetched and checked.
- [Landmark signatures](formats/signatures.md): finding a build's routines without Nokia's bytes.
- [LSD1](formats/lsd1.md): the Lead3 DSP's instruction trace.
- [LST1](formats/lst1.md): the ARM core's lockstep trace.
- [Hash folds](formats/hash-folds.md): the hashes goldens hold.

Other formats are described in the rustdoc of the crates that read them.

## Reference

- [The phones](reference/phones.md) · [the known limitations](reference/known-limitations.md) ·
  [the app's feature flags](reference/flags.md) · [`ngfxe run`'s flags](reference/cli-flag-map.md) ·
  [the gate's environment](reference/environment.md) · [the decisions](decisions.md)
