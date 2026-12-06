<!-- SPDX-License-Identifier: MPL-2.0 -->

# @ngfxe/brand

What every ngfxe page shows alike, over the UI kit: the wordmark, where the project lives, the desktop programs' update
notice and the appearance controls. It imports the kit alone and is used by the emulator's app, the firmware studio, the
catalog browser and the landing site; a page's own words stay in the page.

| Import | What |
|---|---|
| `@ngfxe/brand/wordmark` | ngfxe's wordmark: five glyphs of "Nokia Cellphone FC" as pixel cells, one SVG path |
| `@ngfxe/brand/project` | where the project lives: its repository, the desktop app's download, the releases |
| `@ngfxe/brand/update` | the desktop programs' update notice and its menu items |
| `@ngfxe/brand/appearance` | the appearance commands and menu: the colour mode and the hue |
| `@ngfxe/brand/styles.css` | the brand's classes, imported after the kit's styles |

## Credits

The wordmark draws "ngfxe" in five glyphs of "Nokia Cellphone FC" by Zeh Fernando (2003), a font its dafont listing
marks "100% Free", with no other terms recorded (`LicenseRef-Nokia-Cellphone-FC`; its terms in
`data/licences/nokia-cellphone-fc.txt`). The glyphs were read from the copy in
[HaxeFlixel's repository](https://github.com/HaxeFlixel/flixel) (`assets/fonts/nokiafc22`), whose MIT licence does not
cover the font; no font file ships.
