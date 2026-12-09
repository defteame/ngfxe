<!-- SPDX-License-Identifier: MPL-2.0 -->

# @ngfxe/preview

What a phone's file is, in words and pictures, over the UI kit: its kind, its facts, its thumbnail in a list and its
preview. The emulator's app shows a phone's files with it, and the firmware studio can show an image's. It imports the
kit alone; what a file is comes with it (`FileView`, which each app's own protocol generates in this shape), and nothing
here tells a kind from the bytes.

| What | Does |
|---|---|
| `Preview` | a file's picture, its badges and its facts; a kind with no viewer gets its icon and what the host gives in its place |
| `Thumb`, `Thumbs` | a row's thumbnail, made while the row is in view and kept while the list is |
| `kindWords`, `rowFacts`, `factsOf`, `MARK_WORDS`, `saveTo` | the words for a file, once for every page |
| `Decoder` | a host's own decoder for the kinds the browser has none for |
| `@ngfxe/preview/decoder` | that decoder in a browser: an animated GIF's frames and a wireless bitmap, by the preview module (`ngfxe-web-preview`) in a worker of its own |
| `hostDecoder` | the same kinds by the page's host (the desktop's files helper), which gives a picture as bytes |

JPEG, PNG, BMP and a GIF's first frame are the browser's to decode, for a preview and a thumbnail alike. The worker is
handed its module by the page and fetches nothing; it is ended, whatever it is doing, when a file takes five seconds.
Where it cannot run, a GIF shows its first frame. A picture is refused, in a sentence, past 16 megapixels. A small one is enlarged in whole steps of the screen's
pixels; one with transparency stands on white.

A page that uses it imports `@ngfxe/preview/styles.css` after the kit's styles.
