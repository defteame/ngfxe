<!-- SPDX-License-Identifier: MPL-2.0 -->

# The desktop app's icons

The emulator's mark: the Nokia 6220's outline filled, with its screen cut out, drawn by the project (no photograph's
pixel and no maker's mark in it). Its one source is the web app's page icon,
[`src/emulator/apps/ngfxe-app-ui/public/favicon.svg`](../../ngfxe-app-ui/public/favicon.svg); the files here are made
from it, never edited by hand. They show the mark near white on a near black tile with rounded corners, so it reads on
a light and a dark taskbar alike.

| File | What | Read by |
|---|---|---|
| `icon.ico` | the icon at 16, 24, 32, 48, 64, 128 and 256 pixels; the mark is drawn again on whole pixels at the first three | the Windows build: the program's, the window's and the installer's icon |
| `icon.png` | the icon at 512 pixels | Tauri off Windows |

The firmware studio has the same two files, made the same way. The same maker writes the page's home-screen and
install icons beside `favicon.svg`: `icon-192.png` and `icon-512.png` on the tile, `apple-touch-icon.png` and
`icon-maskable-512.png` on the whole square, whose corners the phone cuts. The firmware studio's and the catalog
browser's pages have the same `favicon.svg`.

## Remaking them

After changing `favicon.svg`, remake the files and commit them with it:

```sh
cd src/emulator/apps/ngfxe-app-ui
npm run icons            # writes icon.ico, icon.png and the pages' icons from favicon.svg
npm run icons -- --check # checks the files hold what the maker draws
```

The maker, `src/emulator/apps/ngfxe-app-ui/src/shared/brand/mark.ts`, is plain arithmetic with no browser or image
library, so the pixels are the same on every machine. The PNGs' compressed bytes may differ with Node's zlib, so the
check and its unit test (`mark.test.ts`) compare the decoded pictures, not the bytes.
