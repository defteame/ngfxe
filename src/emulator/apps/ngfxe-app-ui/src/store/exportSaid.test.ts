// SPDX-License-Identifier: MPL-2.0
// An Export that fails (a phone's, a flash image's) is said once. The core says why in a notice, which the page shows,
// and refuses the request with the same words, which the page does not show again. A refusal the core said nothing of
// (the app's own mock's, a client's given-up wait) the page says itself, once. Counted as the page shows them, not as
// the core sends them.
import { describe, expect, it } from "vitest";

import { ngMock, running, started, type Harness } from "../test/harness";

/** Each showing of `text` the page makes from now on: a notice raised (over a phone) or a message put up (Home). */
function showings(h: Harness, text: string): () => string[] {
  const seen: string[] = [];
  let { notice, message } = h.store.getState();
  h.store.subscribe((s) => {
    if (s.notice !== notice && s.notice?.text === text) seen.push(`notice ${String(s.notice.id)}`);
    if (s.message !== message && s.message?.text === text) seen.push("message");
    ({ notice, message } = s);
  });
  return () => seen;
}

/** `@ngfxe/core`'s mock refuses an Export of a key it does not hold as the real core does: a notice, then the refusal
 *  in the same words. */
const MISSING = "Export: nothing is not in the mock's memory";

describe("an Export that fails", () => {
  it("is said once on Home: the core's notice, never again from the refusal", async () => {
    const h = await started(undefined, ngMock());
    const shown = showings(h, MISSING);
    await h.store.getState().exportPhone("nothing");
    expect(shown()).toEqual(["message"]);
  });

  it("is said once over a running phone: one notice raised", async () => {
    const h = await started(undefined, ngMock());
    await h.store.getState().powerOn();
    await running(h);
    const shown = showings(h, MISSING);
    await h.store.getState().exportPhone("nothing");
    expect(shown()).toHaveLength(1);
    expect(shown()[0]).toMatch(/^notice /);
  });

  it("is said once for a flash image's export as well: the core's notice, never again from the refusal", async () => {
    const h = await started(undefined, ngMock());
    const words = "Export flash image: nothing is not in the mock's memory";
    const shown = showings(h, words);
    await h.store.getState().exportImage("nothing");
    expect(shown()).toEqual(["message"]);
  });

  it("is said by the page where the core said nothing of it: its refusal alone, once", async () => {
    // the app's own mock refuses with no notice
    const h = await started();
    const shown = showings(h, "Export: no such phone");
    await h.store.getState().exportPhone("nothing");
    expect(shown()).toEqual(["message"]);
  });
});
