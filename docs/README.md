<!-- SPDX-License-Identifier: MPL-2.0 -->

# Documentation

The documentation of ngfxe, for people who run it, host it or work on its code. Start from what you want to do. Every
page is listed below, by kind.

| To … | Read |
|---|---|
| run ngfxe | [running ngfxe](guide/running-ngfxe.md); to serve it to others, [hosting ngfxe yourself](guide/self-hosting.md) |
| know what works | [what runs today](../README.md#what-runs-today), [the phones](reference/phones.md) feature by feature, then [the known limitations](reference/known-limitations.md) |
| understand the design | [the architecture overview](architecture/overview.md), then your area's page |
| contribute | [the contributor guide](../CONTRIBUTING.md), then [adding a phone](guide/adding-a-phone.md), [a processor](guide/adding-a-processor.md) or [a skin](guide/adding-a-skin.md) |
| read or write a file ngfxe uses | [the formats](#formats) |
| know why something is so | [the decisions](decisions.md) |

Each crate's `README.md` and its rustdoc (`cargo doc --open`) hold the detail these pages leave out.

## Guides

- [Running ngfxe](guide/running-ngfxe.md): the desktop app, the web app and the command line, the firmware you bring,
  and what you can do with a running phone.
- [The computer's keyboard](guide/keyboard.md): which key of your computer presses which key of a phone.
- [Phone content](guide/phone-content.md): looking at, saving and exporting what a phone holds, and adding files to
  it.
- [Hosting ngfxe yourself](guide/self-hosting.md): serving the web app to others, with its gateway.
- [Adding a phone](guide/adding-a-phone.md): a new phone, a board revision or user hardware.
- [Adding a processor](guide/adding-a-processor.md): an instruction-set core, and optionally a translator front end
  for it.
- [Adding a skin](guide/adding-a-skin.md): from a photograph or a drawing to a skin package.
- [The skin editor](guide/skin-editor.md): drawing and correcting a skin's outlines on its picture.
- [Releasing ngfxe](guide/releasing.md): the maintainers' order of work for a release.

## Reference

- [The phones](reference/phones.md): what ngfxe supports on each phone it runs, feature by feature.
- [The known limitations](reference/known-limitations.md): what ngfxe does not do yet, or does more simply than the
  phone.
- [The app's feature flags](reference/flags.md): every flag of the app, and the other names its address may carry.
- [`ngfxe run`'s flags](reference/cli-flag-map.md): the session's flags, by group.
- [The gate's environment](reference/environment.md): the `NGFXE_*` variables the gate and the developer commands read
  and set.
- [The decisions](decisions.md): the standing decisions behind the design, each with its reason.

## Architecture

- [Overview](architecture/overview.md): the products, the layers and their rules, one phone run, the words.
- [The machine](architecture/machine.md): nodes, time and the step, effects and ports, state and saves, run-ahead.
- [Processors and the DSP](architecture/processors-and-dsp.md): the ARM core, the translator, the Lead3, LLE and HLE.
- [The sound](architecture/sound.md): the stream the host hears, the way out of the phone, the level each sound
  plays at.
- [Phones as data](architecture/phones-as-data.md): families, descriptors, products, builds and dies, the product
  catalog.
- [Hardware coverage](architecture/hardware-coverage.md): how far the emulator covers each family, node and part the
  product catalog lists; the families [`upp`](architecture/families/upp.md), [`tiku`](architecture/families/tiku.md)
  and [`wd2`](architecture/families/wd2.md).
- [The apps](architecture/apps.md): the command line, the web and desktop apps, skins, content, host links, the
  internet, the studio.
- [The UI](architecture/ui.md): the design system the apps' pages share, its tokens, its densities and its rules.
- [The palette](architecture/palette.md): the theme's colours and their contrast ratios, in numbers.
- [Registries](architecture/registry.md): where the apps' downloads come from, and how they are trusted.
- [The layout](architecture/repo-layout.md): every folder and crate.

## Formats

- [Registries](formats/registry.md): the index the apps download from, its flash images, parts and signature.
- [Skin packages](formats/skin.md): how a phone is shown, field by field, with its JSON Schema.
- [The registry's flash images](formats/images-manifest.md): the older manifest of flash images, and how one is
  published, fetched and checked.
- [Memory cards](formats/memory-card.md): the file a phone's memory card is kept in.
- [DiskOnChips](formats/diskonchip.md): the file the contents of a phone's DiskOnChip are kept in.
- [Landmark signatures](formats/signatures.md): finding a build's routines without Nokia's bytes.
- [LSD1](formats/lsd1.md): the Lead3 DSP's instruction trace.
- [LST1](formats/lst1.md): the ARM core's lockstep trace.
- [Hash folds](formats/hash-folds.md): the hashes goldens hold.

Other formats are described in the rustdoc of the crates that read them.
