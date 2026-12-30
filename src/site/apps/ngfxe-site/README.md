<!-- SPDX-License-Identifier: MPL-2.0 -->

# ngfxe-site

ngfxe's landing page. It shows the wordmark on a Nokia 6220 outline, what ngfxe is, and the ways in: Try it now (a Nokia
6220 in the web app at once), Web app, the download and Source on GitHub. The download's button is for the device the
page is open on, Android or else Windows (the stylesheet's `android`), and its end opens the list of every download.
One list in `src/release.ts` makes both: another system is one more entry there, its words and its sign. At the foot,
below the phone, are who made it, the vote for the next phone, the roadmap, the DCT-3 project, the licence, the notices
and the note that ngfxe is not affiliated with Nokia. It is built with React and the shared UI kit and rendered to HTML
at build time: the page runs no script, loads nothing from another site and keeps no cookie.

| Part | Files |
|---|---|
| the words | `src/words.ts` |
| where the links go: the app's address in each environment, Try it's path; the site's own address | `src/targets.ts` |
| the repository, its licence and the release files the downloads name | `src/release.ts` |
| the page and its styles | `src/Landing.tsx`, `src/render.tsx`, `src/styles.css` |
| the download's button and its list | `src/Downloads.tsx` |
| the phone's outline behind the page | `src/Outline.tsx` |
| the picture a shared link shows, drawn from the outline | `public/preview.png`, `test/preview-picture.mjs` |
| the build: one environment's page, the icons, the access link page where a site is gated, ngfxe's schemas | `vite.config.ts` |

A build is for one environment, `local`, `dev` or `prod`, whose file in `deploy/env/` says where the app is:

```sh
npm run build -w ngfxe-site -- --mode dev     # or NGFXE_ENV=dev; dist/ is the site
npm run dev -w ngfxe-site                     # the local environment's page on http://127.0.0.1:5175/
```

`cargo xtask web` builds it for the local environment into the build's `site/` folder, which the root's
`npm run preview` serves beside the app; `npm run check` runs its type check, lints and tests.

The page's first line is the project's description without its "open-source", otherwise the same words as in the README,
the app's page and manifest, the desktop app and the release's notes; `src/Landing.test.tsx` holds them to it, and the phones a search result names to the
ones the app offers.

Where the environment's file says where the site is (`site`), the page's head has its address and what a shared link
shows, and the build writes `robots.txt` and `sitemap.xml`. After a change of the outline or the wordmark, draw the
picture again, with the dev server running, and look at it:

```sh
node test/preview-picture.mjs --url http://127.0.0.1:5175/     # in this folder
```

The site also serves ngfxe's schemas where each `$id` says: the build copies the repository's `schemas/*.schema.json`
(the registry's index and a skin's manifest, not the examples beside them) unchanged under `schemas/`, and fails on a
schema whose `$id` names another place. Its `_headers` serve them as JSON Schema, readable from any origin
(`ngfxe-site-policy`'s `SITE_PATH_HEADERS`).

The outline is drawn from geometry measured on the grey look's front picture of the 6220's skin in the assets, so no
pixel of the picture ships. The name on its screen is ngfxe's wordmark (`@ngfxe/brand`, whose README credits its font).
