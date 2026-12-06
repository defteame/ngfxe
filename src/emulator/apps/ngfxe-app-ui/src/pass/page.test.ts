// SPDX-License-Identifier: MPL-2.0
// The access link's page (the code from the fragment into the gate's cookie, then on to the app) and the installed
// app's start (`?start`).

import { describe, expect, it } from "vitest";

import { codeOfFragment, cookieValue, gateRefused, isGateCookie, keepText } from "./code";
import { codeOfInput, run, WORDS, type PassDeps } from "./page";

const CODE = "Ab0_-Ab0_-Ab0_-Ab0_-Ab";
const GATE = { schema: "ngfxe.gate/1", env: "dev", cookie: "__Secure-ngfxe_code_dev", domain: "ngfxe.com", days: 90 };

/** A page at `href`, its `gate.json` answered by `answer`, its cookie jar keeping what a browser on its host keeps. */
function rig(href: string, answer: (u: URL) => Promise<Response>, keeps = true) {
  document.body.innerHTML = `<p id="words"></p><p id="actions"></p>`;
  const jar = new Map<string, string>();
  const doc = {
    getElementById: (id: string) => document.getElementById(id),
    createElement: (tag: string) => document.createElement(tag),
    get cookie() {
      return [...jar].map(([k, v]) => `${k}=${v}`).join("; ");
    },
    set cookie(text: string) {
      const [pair = "", ...attrs] = text.split(";");
      const at = pair.indexOf("=");
      const [k, v] = [pair.slice(0, at), pair.slice(at + 1)];
      if (!keeps) return;
      if (attrs.some((a) => a.trim() === "Max-Age=0")) jar.delete(k);
      else jar.set(k, v);
    },
  } as unknown as Document;
  const url = new URL(href);
  const went: string[] = [];
  const replaced: string[] = [];
  const asked: string[] = [];
  const d: PassDeps = {
    doc,
    loc: {
      hash: url.hash,
      href: url.href,
      pathname: url.pathname,
      search: url.search,
      replace: (u: string) => went.push(u),
    },
    history: { replaceState: (_s: unknown, _t: string, u?: string | URL | null) => replaced.push(String(u)) },
    fetcher: ((u: URL) => {
      asked.push(u.href);
      return answer(u);
    }) as unknown as typeof fetch,
  };
  return { d, jar, went, replaced, asked };
}

describe("the access link's page", () => {
  it("keeps the code and goes to the app, the fragment gone from the address first", async () => {
    const r = rig(`https://app-dev.ngfxe.com/pass/#${CODE}`, () => Promise.resolve(Response.json(GATE)));
    expect(await run(r.d)).toBe("kept");
    expect(r.replaced).toEqual(["/pass/"]);
    expect(r.asked).toEqual(["https://app-dev.ngfxe.com/pass/gate.json"]);
    expect(r.jar.get("__Secure-ngfxe_code_dev")).toBe(CODE);
    expect(r.went).toEqual(["https://app-dev.ngfxe.com/"]);
    expect(keepText(GATE, CODE)).toBe(
      `__Secure-ngfxe_code_dev=${CODE}; Domain=ngfxe.com; Path=/; Max-Age=7776000; Secure; SameSite=Lax`,
    );
  });

  it("without a code says how one gets in, and forgets a code this browser holds", async () => {
    const r = rig("https://app-dev.ngfxe.com/pass/#not-a-code", () => Promise.resolve(Response.json(GATE)));
    r.jar.set("__Secure-ngfxe_code_dev", CODE);
    expect(await run(r.d)).toBe("no-link");
    expect(r.replaced).toEqual(["/pass/"]);
    expect(r.went).toEqual([]);
    expect(document.getElementById("words")?.textContent).toBe(WORDS.noLink);
    const forget = document.querySelector("#actions button");
    expect(forget?.textContent).toBe(WORDS.forget);
    (forget as HTMLButtonElement).click();
    expect(r.jar.size).toBe(0);
    expect(document.getElementById("words")?.textContent).toBe(WORDS.forgotten);
    // nothing held: nothing to forget
    const none = rig("https://app-dev.ngfxe.com/pass/", () => Promise.resolve(Response.json(GATE)));
    expect(await run(none.d)).toBe("no-link");
    expect(none.replaced).toEqual([]);
    expect(document.querySelector("#actions button")).toBeNull();
  });

  it("says so where the site has no gate, and where the browser did not keep the code", async () => {
    const open = rig(`http://127.0.0.1:8433/pass/#${CODE}`, () =>
      Promise.resolve(new Response("no such file", { status: 404 })),
    );
    expect(await run(open.d)).toBe("ungated");
    expect(document.getElementById("words")?.textContent).toBe(WORDS.ungated);
    expect(document.querySelector("#actions a")?.getAttribute("href")).toBe("http://127.0.0.1:8433/");
    expect(open.jar.size).toBe(0);
    const refused = rig(`http://app-dev.ngfxe.com/pass/#${CODE}`, () => Promise.resolve(Response.json(GATE)), false);
    expect(await run(refused.d)).toBe("not-kept");
    expect(refused.went).toEqual([]);
    const unread = rig(`https://app-dev.ngfxe.com/pass/#${CODE}`, () => Promise.reject(new TypeError("offline")));
    expect(await run(unread.d)).toBe("unread");
    expect(unread.replaced).toEqual(["/pass/"]);
    // the reload it asks for, a button away
    expect(document.querySelector("#actions button")?.textContent).toBe(WORDS.reload);
  });

  it("starts the installed app straight on with a code the site still takes", async () => {
    // the gate's description beside the page; the app's env.json, the probe, answered as the site answers it
    const site = (envStatus: number) => (u: URL) =>
      Promise.resolve(
        u.pathname.endsWith("gate.json") ? Response.json(GATE) : new Response("{}", { status: envStatus }),
      );
    const kept = rig("https://app-dev.ngfxe.com/pass/?start", site(200));
    kept.jar.set("__Secure-ngfxe_code_dev", CODE);
    expect(await run(kept.d)).toBe("started");
    expect(kept.asked).toEqual(["https://app-dev.ngfxe.com/pass/gate.json", "https://app-dev.ngfxe.com/env.json"]);
    expect(kept.went).toEqual(["https://app-dev.ngfxe.com/"]);
    // offline (the probe answered by no one): on to the app, whose kept page the service worker opens
    const offline = rig("https://app-dev.ngfxe.com/pass/?start", (u) =>
      u.pathname.endsWith("gate.json")
        ? Promise.resolve(Response.json(GATE))
        : Promise.reject(new TypeError("offline")),
    );
    offline.jar.set("__Secure-ngfxe_code_dev", CODE);
    expect(await run(offline.d)).toBe("started");
    // a site with no gate: straight on
    const open = rig("http://127.0.0.1:8433/pass/?start", () => Promise.resolve(new Response("", { status: 404 })));
    expect(await run(open.d)).toBe("started");
    expect(open.went).toEqual(["http://127.0.0.1:8433/"]);
  });

  it("asks the installed app for the link or its code where it holds none the site takes, and keeps it as the link does", async () => {
    let envStatus = 403;
    const r = rig("https://app-dev.ngfxe.com/pass/?start", (u) =>
      Promise.resolve(
        u.pathname.endsWith("gate.json") ? Response.json(GATE) : new Response("{}", { status: envStatus }),
      ),
    );
    expect(await run(r.d)).toBe("asks");
    expect(document.getElementById("words")?.textContent).toBe(WORDS.startAsk);
    expect(r.asked).toEqual(["https://app-dev.ngfxe.com/pass/gate.json"]);
    const input = document.querySelector<HTMLInputElement>("#actions form input");
    const form = document.querySelector<HTMLFormElement>("#actions form");
    expect(input?.getAttribute("aria-label")).toBe(WORDS.field);
    expect(document.querySelector("#actions form button")?.textContent).toBe(WORDS.open);
    const submit = async (text: string) => {
      if (input) input.value = text;
      form?.dispatchEvent(new Event("submit", { cancelable: true }));
      await new Promise((ok) => setTimeout(ok, 0));
    };
    await submit("not a link");
    expect(document.getElementById("words")?.textContent).toBe(WORDS.notACode);
    expect(r.jar.size).toBe(0);
    // a code the site does not take: kept, probed, refused — asked again
    await submit(`https://app-dev.ngfxe.com/pass/#${CODE}`);
    expect(r.jar.get("__Secure-ngfxe_code_dev")).toBe(CODE);
    expect(document.getElementById("words")?.textContent).toBe(WORDS.notOpened);
    expect(r.went).toEqual([]);
    // the right one, typed alone: on to the app
    envStatus = 200;
    await submit(`  ${CODE}  `);
    expect(r.went).toEqual(["https://app-dev.ngfxe.com/"]);
    // a code held that the site no longer takes: asked for the new one, in those words
    const stale = rig("https://app-dev.ngfxe.com/pass/?start", (u) =>
      Promise.resolve(u.pathname.endsWith("gate.json") ? Response.json(GATE) : new Response("", { status: 403 })),
    );
    stale.jar.set("__Secure-ngfxe_code_dev", CODE);
    expect(await run(stale.d)).toBe("asks");
    expect(document.getElementById("words")?.textContent).toBe(WORDS.startRefused);
  });

  it("reads codes and gates by their form alone", () => {
    expect(codeOfInput(`https://app.ngfxe.com/pass/#${CODE}`)).toBe(CODE);
    expect(
      codeOfInput(` ${CODE}
`),
    ).toBe(CODE);
    expect(codeOfInput(`#${CODE}`)).toBe(CODE);
    expect(codeOfInput("https://app.ngfxe.com/pass/")).toBeNull();
    expect(codeOfFragment(`#${CODE}`)).toBe(CODE);
    for (const bad of ["", "#", "#short", `#${CODE} `, `#${CODE}/x`]) expect(codeOfFragment(bad)).toBeNull();
    expect(cookieValue("a=1; __Secure-x=v=w", "__Secure-x")).toBe("v=w");
    expect(cookieValue("a=1", "b")).toBeNull();
    expect(isGateCookie(GATE)).toBe(true);
    expect(isGateCookie({ ...GATE, cookie: "ngfxe_code_dev" })).toBe(false);
    expect(isGateCookie({ ...GATE, domain: ".ngfxe.com" })).toBe(false);
    expect(isGateCookie({ ...GATE, days: 0 })).toBe(false);
    // a probe of env.json: the edge's 403 and any redirect are the gate's refusal
    for (const [type, status] of [
      ["opaqueredirect", 0],
      ["basic", 403],
      ["basic", 302],
      ["basic", 399],
    ] as const)
      expect(gateRefused({ type, status })).toBe(true);
    for (const status of [200, 204, 404, 500]) expect(gateRefused({ type: "basic", status })).toBe(false);
  });
});
