// SPDX-License-Identifier: MPL-2.0
// The landing page as HTML for `index.html` (`vite.config.ts`): the body, and the head's title, description and icons
// (the app's mark, which the build copies beside the page). Where the environment says where the site is, the head has
// the page's own address and what a shared link shows (Open Graph, which the messengers and social sites read): the
// title, the description and `public/preview.png`, drawn from the page's own outline by `test/preview-picture.mjs`.

import { renderToStaticMarkup } from "react-dom/server";

import { Landing } from "./Landing";
import type { Targets } from "./targets";
import { WORDS } from "./words";

/** The picture of a shared link beside the page, and its size in pixels, which a reader lays out before it loads. */
export const PREVIEW = { file: "preview.png", width: 1200, height: 630 } as const;

/** The page's body (`page`) and head lines (`head`) for `targets`. */
export function renderPage(targets: Targets): { head: string; page: string } {
  const head = renderToStaticMarkup(
    <>
      <title>{WORDS.title}</title>
      <meta name="description" content={WORDS.description} />
      {targets.site !== null && (
        <>
          <link rel="canonical" href={targets.site} />
          <meta property="og:type" content="website" />
          <meta property="og:site_name" content={WORDS.name} />
          <meta property="og:url" content={targets.site} />
          <meta property="og:title" content={WORDS.title} />
          <meta property="og:description" content={WORDS.description} />
          <meta property="og:image" content={new URL(PREVIEW.file, targets.site).href} />
          <meta property="og:image:width" content={String(PREVIEW.width)} />
          <meta property="og:image:height" content={String(PREVIEW.height)} />
          <meta property="og:image:alt" content={WORDS.preview} />
          <meta name="twitter:card" content="summary_large_image" />
        </>
      )}
      <link rel="icon" href="favicon.svg" type="image/svg+xml" />
      <link rel="apple-touch-icon" href="apple-touch-icon.png" />
    </>,
  );
  return { head, page: renderToStaticMarkup(<Landing targets={targets} />) };
}
