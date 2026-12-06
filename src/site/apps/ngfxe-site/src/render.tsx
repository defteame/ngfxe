// SPDX-License-Identifier: MPL-2.0
// The landing page as HTML for `index.html` (`vite.config.ts`): the body, and the head's title, description and icons
// (the app's mark, which the build copies beside the page).

import { renderToStaticMarkup } from "react-dom/server";

import { Landing } from "./Landing";
import type { Targets } from "./targets";
import { WORDS } from "./words";

/** The page's body (`page`) and head lines (`head`) for `targets`. */
export function renderPage(targets: Targets): { head: string; page: string } {
  const head = renderToStaticMarkup(
    <>
      <title>{WORDS.title}</title>
      <meta name="description" content={WORDS.description} />
      <link rel="icon" href="favicon.svg" type="image/svg+xml" />
      <link rel="apple-touch-icon" href="apple-touch-icon.png" />
    </>,
  );
  return { head, page: renderToStaticMarkup(<Landing targets={targets} />) };
}
