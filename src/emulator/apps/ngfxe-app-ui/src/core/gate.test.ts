// SPDX-License-Identifier: MPL-2.0
// The access code as the app meets it: renewed at each load, forgotten on asking, and a failed load told apart by one
// probe of env.json (a changed code: 403, or a redirect to the front door).

import { describe, expect, it } from "vitest";

import { CODE_CHANGED, forgetCode, holdsCode, probeGate, renewCode, wordsOfProbe } from "./gate";

const GATE = { cookie: "__Secure-ngfxe_code_prod", domain: "ngfxe.com", days: 90 };
const CODE = "AAAAAAAAAAAAAAAAAAAAAA";

function jar(cookies: string) {
  const set: string[] = [];
  return {
    set,
    doc: {
      get cookie() {
        return cookies;
      },
      set cookie(v: string) {
        set.push(v);
      },
    },
  };
}

describe("the access code in the app", () => {
  it("renews a code the page holds, and forgets it", () => {
    const held = jar(`theme=dark; __Secure-ngfxe_code_prod=${CODE}`);
    expect(holdsCode(GATE, held.doc.cookie)).toBe(true);
    expect(renewCode(GATE, held.doc)).toBe(true);
    expect(held.set).toEqual([
      `__Secure-ngfxe_code_prod=${CODE}; Domain=ngfxe.com; Path=/; Max-Age=7776000; Secure; SameSite=Lax`,
    ]);
    forgetCode(GATE, held.doc);
    expect(held.set[1]).toBe("__Secure-ngfxe_code_prod=; Domain=ngfxe.com; Path=/; Max-Age=0; Secure; SameSite=Lax");
    const none = jar("__Secure-ngfxe_code_dev=x");
    expect(holdsCode(GATE, none.doc.cookie) || renewCode(GATE, none.doc) || renewCode(null, none.doc)).toBe(false);
    expect(none.set).toEqual([]);
  });

  it("tells a changed code from the rest by one probe of env.json", async () => {
    const answering = (r: Response | Error) =>
      ((_u: URL, init: RequestInit) => {
        expect(init).toMatchObject({ cache: "no-store", redirect: "manual" });
        return r instanceof Error ? Promise.reject(r) : Promise.resolve(r);
      }) as unknown as typeof fetch;
    const base = "https://app.ngfxe.com/";
    expect(await probeGate(answering(Response.json({ schema: "ngfxe.env/1" })), base)).toBe("open");
    expect(await probeGate(answering(new Response("blocked", { status: 403 })), base)).toBe("refused");
    expect(await probeGate(answering(new Response(null, { status: 302 })), base)).toBe("refused");
    expect(await probeGate(answering(new TypeError("offline")), base)).toBe("offline");
    expect(wordsOfProbe("refused")).toBe(`${CODE_CHANGED}.`);
    expect(CODE_CHANGED).toBe("This access code no longer works: ask for the new link. Your phone instances are kept");
    expect(wordsOfProbe("refused")).not.toContain("Back up all phones");
    expect(wordsOfProbe("open") ?? wordsOfProbe("offline")).toBeNull();
  });
});
