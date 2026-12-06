// SPDX-License-Identifier: MPL-2.0
// The access link's page's script (`pass/index.html`; `./page.ts` says what it does): the colour mode this browser
// keeps first, then the page's work.

import { pageStorage } from "@ngfxe/ui-kit/storage";

import { run, showMode } from "./page";

showMode(document, (key) => pageStorage.get(key));
void run({ doc: document, loc: window.location, history: window.history, fetcher: window.fetch.bind(window) });
