<!-- SPDX-License-Identifier: MPL-2.0 -->

# The catalog browser

A web app for reading [the product catalog](../../data/README.md) on your own computer: every product type with its
facts, builds, hardware and pictures, and the hardware inventory, to filter, sort, group, place on a timeline and
compare. It uses ngfxe's UI kit and theme, and works from a phone's width to a wide window, with a mouse or a finger.
It only reads the catalog's files.

The app is under the Mozilla Public License 2.0 ([LICENSE](../../../../LICENSE)); *Settings › Licences* lists the
packages it is built from.

## Running it

Node 22.18 or later. `npm ci` at the repository's root installs the npm workspace this app belongs to. Then, in this
folder:

```sh
npm start       # builds the page, then serves it at http://127.0.0.1:8460/
npm run serve   # serves the page built last
npm run dev     # serves the page from its sources, with hot reload
```

The server takes these options (`node server/main.ts --help` lists them). An option wins over its environment variable.

| Option | Environment | Default |
|---|---|---|
| `--catalog <dir>` | `CATALOG_DIR` | `src/product-catalog/data/` |
| `--pictures <dir>` | `CATALOG_PICTURES_DIR` | `modules/ngfxe-assets/product-catalog/` |
| `--originals <dir>` | `CATALOG_ORIGINALS_DIR` | none: no original is served |
| `--host <address>` | `HOST` | `127.0.0.1` |
| `--port <n>` | `PORT` | `8460` |
| `--poll <ms>` | `CATALOG_POLL_MS` | `0`: the system's change notifications alone |
| `--allow-host <name>` | `CATALOG_ALLOWED_HOSTS`, comma-separated | none beyond `localhost`, `127.0.0.1` and `[::1]` |

`--no-watch` turns the change notifications off; with no `--poll`, the catalog is read once. `--check` reads it,
prints what it found and its problems, and exits with 1 if a file could not be read. A wrong option exits with 2.

## Where the facts and pictures come from

The facts are the catalog's YAML files in `src/product-catalog/data/`. The pictures are display copies in the
assets' `product-catalog/` folder (the `modules/ngfxe-assets` submodule), shown as they are: no thumbnail is made. The
originals are kept outside the repository ([the originals](../../data/SCHEMA.md#the-originals)). The server serves
one only when started with `--originals <dir>`, a folder that holds them as
`<generation>/<folder>/<name>-original.<ext>`, and only the file whose size and SHA-256 match the picture's record.

## Keep it on your computer

The pictures include Nokia's press photos ([the assets' notice](https://github.com/defteame/ngfxe-assets/blob/main/NOTICE.md)),
so the server listens on `127.0.0.1` and answers only requests addressed to this computer (`localhost`, `127.0.0.1`,
`[::1]`, or a name `--allow-host` gives). Do not serve it beyond this computer. The page loads nothing from another
site: its fonts and libraries are bundled, and its Content-Security-Policy allows this server alone.

## Appearance

The app uses ngfxe's appearance: dark unless *Settings* chooses light or the system's mode, with the accent's hue and
the density. The choice is kept per browser and per address, so the app on another port keeps its own.

## What it shows

Every view is its address: the filters, the sort, the groups, the columns and the view itself are in the URL.

| Address | Page |
|---|---|
| `/` | the overview: the counts by generation, family, category, census, year and more, and the inventory by kind; every number and bar links to the list it counts |
| `/products` | the product types as a table, a gallery, a timeline or the sentences a search finds; a model's variants fold into one row |
| `/products/<designator>` | a product type: its pictures, its account and specification with their sources, then its facts, photos, hardware, builds, relatives, open questions and sources |
| `/products/<designator>/family` | its model's types, its line, and the phones on the same engine |
| `/hardware`, `/hardware/<item>` | the hardware inventory with its families, nodes and kinds; an item's page lists every product type that carries it |
| `/compare?ids=A,B` | two to five product types side by side, with the rows that differ marked |
| `/problems` | what could not be read, what the schema refuses, files that disagree, an `index.yaml` older than an edit; the product types without a picture; `corrections.yaml` |
| `/sources` | the sources the statements cite, by id |

A product type opens in the side panel beside the list, or in a sheet on a narrow window; *Open page* opens its page.

### Filters

The facets are made from the data, each value with its count. The query box (`/` focuses it) takes free text and a
filter language; its help button lists the forms with examples. The filters in force show as chips under the box.

| Written | Holds where |
|---|---|
| `6610`, `"lcd color"` | a name, designator, chip or part name contains it (`text:word` searches every statement too) |
| `family:upp`, `family:upp,wd2`, `soc:"UPP8M v3*"` | the field has the value, or one of the values (`*` stands for any run) |
| `ui~s40`, `parts.display~"130x130"` | a field's value, or a fact cell's statements, contain the text |
| `year>=2003`, `released:2003..2004-Q2` | numbers and dates; a date is the span it names (`2003`, `2003-Q2`, `2003-06`, `2003-06-17`) |
| `has:camera`, `no:photo` | the field is filled, or the product type carries that kind of hardware; or not |
| `-category:terminal`, `NOT x`, `a OR b`, `( )` | not; either; grouping (terms side by side must all hold) |

### Compare

While *Select* is on, a press on a card or a row ticks its product type for the comparison. Each column's menu moves
it or removes it; with a mouse, a column can also be dragged. The ticked set and the settings (the column widths, the
saved views) are kept in this browser and shared by its tabs.

### Keys

`g` then `o`, `p`, `h`, `c`, `s` or `!` goes to the overview, the product types, the hardware, the comparison, the
sources or the problems. `/` goes to the search, Ctrl+K (⌘K on a Mac) opens the commands, and Escape closes the side
panel.

## How it reads the catalog

- The server reads the files where they are: no copy, no database. It reads the YAML as the catalog's library does (a
  port of `src/product-catalog/libs/facts/ngfxe-catalog-facts/src/yaml.rs`, with its refusals in the same words), and
  holds every file to the library's schema, which `cargo xtask catalog gen` writes as `src/model/generated/schema.ts`.
  A catalog of a newer schema is shown as far as it is understood, and the Problems page says so.
- A file that cannot be read is listed on the Problems page with its reason, and the rest is shown.
- The lists' rows come from each product type's summary, from what the library derived into `index.yaml`, and from a
  few readings of the app's own, each marked *read by this app* in *Columns…*.
- When a file of the catalog, its pictures or its originals' folder changes, only the files that changed are parsed
  again, and every open page reads the new reading. A page keeps the old reading until it has the new index and all
  it shows, then swaps them in at once. Where the system gives no change notifications, the server walks the folders
  every two seconds, or as often as `--poll` says.
- Every JSON answer names its reading in a `Catalog-Reading` header and is tagged with it, so a page fetches a body
  again only when the reading changed. A picture's address carries its record's digest, so a browser keeps the
  picture until it changes.
- The server answers GET and HEAD only. It uses Node's built-in modules, `@ngfxe/host-web`'s words for a thrown
  value, and Vite under `--dev`.

## Checks

```sh
npm run check   # types, lint, format, the kit's rules, the server's imports, the unit tests, the page's size
npm run e2e     # builds the page, then walks the main journey in headless Chrome, with a mouse, then a finger
npm run shots -- --url http://127.0.0.1:8460 --out <folder> [--pointer finger] [--widths 390,1440]
npm run shots -- --fixture --out <folder>   # the views the test catalog has, with no Nokia picture
```

- The library's cases hold the ports to it: the YAML reader to `test/yaml-cases.json` and the schema check to
  `test/schema-cases.json`, both written by `cargo xtask catalog gen` and held by `catalog check`.
- The checks between files (the pictures, `same_as`, the inventory's lists, the versions) are this app's own. Only the
  server's tests over the test catalog hold them.
- The tests run over a test catalog written when they start (`test/fixture.ts`): a dozen invented product types in the
  catalog's form, and the worked examples of `test/examples.ts` for a phone's pages. Its pictures are drawn
  (`test/pictures.ts`).
- Other `*-cases.json` files pin what their test measures; `WRITE_CASES=1 npm test` writes them again.
- `npm run size` builds the page and holds its script and CSS to a gzip budget (`scripts/size.mjs`).
- `npm run e2e` and `npm run shots` start Chrome with a fresh profile; set `NGFXE_CHROME` to its path if it is not
  found. Shots of the real catalog show Nokia's pictures: keep them out of the repository.

## Dependencies

The npm workspace's rules hold: every dependency is pinned to an exact version, no install script runs, and every
installed package's licence is on `repo-policy.toml [npm]`.

| Package | What for |
|---|---|
| `@ngfxe/ui-kit`, `@ngfxe/ui-tokens`, `@ngfxe/theme-default`, `@ngfxe/brand` | ngfxe's UI kit, its tokens, the theme and its fonts, the appearance's menu |
| `@ngfxe/host-web` | a thrown value's words, in the server and the page |
| `react`, `react-dom` | the page |
| `zustand` | the server's data in the page |
| `tailwindcss` | the styling |
| `lucide-react` | the icons |

The build and test tools (Vite, Vitest, TypeScript, ESLint, Prettier, happy-dom, Testing Library) are development
dependencies and are not shipped.
