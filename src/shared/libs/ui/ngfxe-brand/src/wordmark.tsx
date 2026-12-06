// SPDX-License-Identifier: MPL-2.0 AND LicenseRef-Nokia-Cellphone-FC
// ngfxe's wordmark, for every page that shows the name as a logo (the landing, the app's top bars, the access link's
// page): "ngfxe" set in "Nokia Cellphone FC" by Zeh Fernando (fatorcaos.com.br), a recreation of the phones' own
// lettering, read from the copy in HaxeFlixel's repository (assets/fonts/nokiafc22), whose MIT licence is HaxeFlixel's
// and not the font's.
// The five glyphs are kept as pixel cells with the font's advances (read from its outlines, 256 units a cell) and
// drawn as one SVG path: no font file ships. Crisp where a page sizes a cell to a whole number of CSS pixels (`COLUMNS`
// cells wide, `ROWS` high). Hidden from screen readers; the page gives the name in text.
//
// The glyphs' cells are the font's, under the font's own terms and not under MPL-2.0: its author lists it as
// "100% Free" (its dafont listing [W: https://www.dafont.com/nokia-cellphone.font, read 2026-11-22], which gives no
// other terms; the font file holds no licence text). `LicenseRef-Nokia-Cellphone-FC` names those terms
// (data/licences/nokia-cellphone-fc.txt); the code around the cells is MPL-2.0. The repository's NOTICE credits the
// font; its notice, as every build's third-party notices carry it (the code of other projects in ngfxe's own packages):
//
// ```text
// "Nokia Cellphone FC" (nokiafc22.ttf), by Zeh Fernando (fatorcaos.com.br), whose copyright it is;
// listed by its author as "100% Free" (https://www.dafont.com/nokia-cellphone.font).
// ngfxe's wordmark draws five of its glyphs, n, g, f, x and e, as their pixel cells; no font file ships.
// ```

/** Each glyph's cells over the lettering's 8 rows (2 above the x-height, 5 in it, 1 below the baseline; `#` a cell
 *  drawn) and its advance in cells, as the font has them. */
const GLYPHS: readonly { rows: readonly string[]; advance: number }[] = [
  { rows: ["", "", "####.", "##.##", "##.##", "##.##", "##.##", ""], advance: 6 }, // n
  { rows: ["", "", ".####", "##.##", "##.##", ".####", "...##", ".###."], advance: 6 }, // g
  { rows: [".##", "##.", "###", "##.", "##.", "##.", "##.", ""], advance: 4 }, // f
  { rows: ["", "", "##.##", "##.##", ".###.", "##.##", "##.##", ""], advance: 6 }, // x
  { rows: ["", "", ".###.", "##.##", "#####", "##...", ".####", ""], advance: 6 }, // e
];

/** The lettering's rows. */
export const ROWS = 8;

/** The lettering as one path (every horizontal run of cells a rectangle) and its width in cells, the last glyph's
 *  spacing left off. */
function lettering(): { d: string; width: number } {
  let d = "";
  let x0 = 0;
  let width = 0;
  for (const { rows, advance } of GLYPHS) {
    rows.forEach((row, y) => {
      for (let x = 0; x < row.length;) {
        if (row[x] !== "#") {
          x += 1;
          continue;
        }
        let end = x;
        while (row[end] === "#") end += 1;
        d += `M${x0 + x} ${y}h${end - x}v1h${x - end}z`;
        width = Math.max(width, x0 + end);
        x = end;
      }
    });
    x0 += advance;
  }
  return { d, width };
}

const { d: LETTERING, width: WIDTH } = lettering();

/** The lettering's width in cells. */
export const COLUMNS = WIDTH;

/** The lettering's path, in cells (a page that cannot render the component keeps a copy, held to this by a test). */
export const WORDMARK_PATH = LETTERING;

/** The wordmark, sized by `className` (a whole number of CSS pixels a cell: `COLUMNS` x `ROWS` of them); in the text's
 *  colour; hidden from screen readers. */
export function Wordmark({ className }: { className?: string }) {
  return (
    <svg
      aria-hidden="true"
      focusable="false"
      data-wordmark=""
      viewBox={`0 0 ${COLUMNS} ${ROWS}`}
      shapeRendering="crispEdges"
      fill="currentColor"
      className={className}
    >
      <path d={LETTERING} />
    </svg>
  );
}

/** ngfxe's name in a product's top bar: the wordmark (2 CSS pixels a cell, 54 x 16) and the product's own name
 *  (`product`: the firmware studio's) in the title's type, read once as a whole by a screen reader. `compact`: the
 *  wordmark alone under the bar's medium width (the bar is a `@container`). */
export function ProductName({ product, compact = false }: { product?: string; compact?: boolean }) {
  return (
    <span className="flex shrink-0 items-center gap-2 select-none">
      <Wordmark className="h-4 w-13.5 shrink-0" />
      {product === undefined ? (
        <span className="sr-only">ngfxe</span>
      ) : (
        <span
          className={`font-heading text-title font-semibold tracking-tight whitespace-nowrap${compact ? " @max-md:sr-only" : ""}`}
        >
          <span className="sr-only">ngfxe </span>
          {product}
        </span>
      )}
    </span>
  );
}
