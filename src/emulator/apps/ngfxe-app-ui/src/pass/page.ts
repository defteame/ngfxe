// SPDX-License-Identifier: MPL-2.0
// The access link's page, `/pass/#<code>`. Outside the gate, it reads the code from the link's fragment (which no
// server sees), takes it out of the address and the history at once, keeps it in the gate's cookie (`pass/gate.json`
// says which, for which domain and how long) and goes to the app with `location.replace`, so Back does not return to
// the link. Without a code, or with a malformed one, it says how to get in and offers to forget a code this browser
// holds; on a site with no gate (no `gate.json`) it says so and links to the app. Its script is its own, under `/pass/`
// (no inline script: the site's CSP).
//
// **The installed app's start** (`/pass/?start`, the manifest's `start_url` on a gated site): an app on iOS's home
// screen keeps its own cookies, apart from Safari's, so it starts here, outside the gate, rather than at a refusal.
// With a code the site still takes (one probe of the app's `env.json`) it goes straight on to the app; with none, or
// one the site no longer takes, a small form (the access link pasted, or its code typed) keeps the code as the link
// does and goes on. On a site with no gate, straight on.

import { LEGACY_MODE_KEY, MODE_KEY, MODES, type Mode } from "@ngfxe/ui-kit/theme-keys";

import { codeOfFragment, cookieValue, forgetText, gateRefused, isGateCookie, keepText, type GateCookie } from "./code";

/** Puts the colour mode this browser keeps (the app's choice, under the kit's key, else its older one; `get` reads the
 *  page's storage) on the page as `data-mode`, which its stylesheet reads, and as its `color-scheme`: dark where none
 *  is kept, as the app is, whatever the system's; light, or the system's, only where chosen. Returns it. */
export function showMode(doc: Document, get: (key: string) => string | null): Mode {
  const known = (v: string | null): v is Mode => (MODES as readonly (string | null)[]).includes(v);
  const own = get(MODE_KEY);
  const old = get(LEGACY_MODE_KEY);
  const mode = known(own) ? own : known(old) ? old : "dark";
  doc.documentElement.dataset.mode = mode;
  doc.querySelector('meta[name="color-scheme"]')?.setAttribute("content", mode === "system" ? "light dark" : mode);
  return mode;
}

/** The page's words. */
export const WORDS = {
  noLink: "Open the access link you were given.",
  ungated: "This site needs no access code.",
  notKept: "The code was not kept: open the link over https://.",
  unread: "Could not read the access settings: reload the page.",
  reload: "Reload",
  forgotten: "Access code forgotten.",
  forget: "Forget code",
  open: "Open ngfxe",
  startAsk: "Enter your access link or code.",
  startRefused: "This code no longer works: paste the new link.",
  notACode: "Not an access link: paste the whole link.",
  notOpened: "Wrong code: paste your access link.",
  field: "Access link or code",
} as const;

/** What the page did. */
export type Outcome = "kept" | "no-link" | "ungated" | "not-kept" | "unread" | "asks" | "started";

/** What the page reads and writes: its document, its address, its history, `fetch`. */
export interface PassDeps {
  doc: Document;
  loc: Pick<Location, "hash" | "href" | "pathname" | "search"> & { replace(url: string): void };
  history: Pick<History, "replaceState">;
  fetcher: typeof fetch;
}

/** The gate the site describes beside this page: the description, `"none"` (no gate here: a `404`), or null when it
 *  could not be read. */
async function readGate(d: PassDeps): Promise<GateCookie | "none" | null> {
  try {
    const r = await d.fetcher(new URL("gate.json", d.loc.href), { cache: "no-store", credentials: "same-origin" });
    if (r.status === 404) return "none";
    if (!r.ok) return null;
    const v: unknown = await r.json();
    return isGateCookie(v) ? { cookie: v.cookie, domain: v.domain, days: v.days } : null;
  } catch {
    return null;
  }
}

/** Says `words` on the page, with `actions` under them. */
function say(doc: Document, words: string, actions: HTMLElement[] = []): void {
  const p = doc.getElementById("words");
  if (p) p.textContent = words;
  const row = doc.getElementById("actions");
  if (row) row.replaceChildren(...actions);
}

/** A link to the app (the folder above this page's). */
function openLink(d: PassDeps): HTMLElement {
  const a = d.doc.createElement("a");
  a.href = new URL("../", d.loc.href).href;
  a.textContent = WORDS.open;
  return a;
}

/** The code a pasted access link carries (its fragment), or a code typed alone, or null. */
export function codeOfInput(text: string): string | null {
  const t = text.trim();
  const at = t.lastIndexOf("#");
  return codeOfFragment(at >= 0 ? t.slice(at) : t);
}

/** Whether the site takes the code the browser now holds: one probe of the app's `env.json` (`no-store`, a redirect not
 *  followed), refused (the edge's `403`, a redirect to the front door) or not (an answer, or none: offline, the app's
 *  kept page opens). */
async function refused(d: PassDeps): Promise<boolean> {
  try {
    const r = await d.fetcher(new URL("../env.json", d.loc.href), {
      cache: "no-store",
      credentials: "same-origin",
      redirect: "manual",
    });
    return gateRefused(r);
  } catch {
    return false;
  }
}

/** The installed app's start: on to the app, or the form. */
async function start(d: PassDeps, gate: GateCookie): Promise<Outcome> {
  const app = new URL("../", d.loc.href).href;
  const held = cookieValue(d.doc.cookie, gate.cookie);
  if (held !== null && held !== "" && !(await refused(d))) {
    d.loc.replace(app);
    return "started";
  }
  const form = d.doc.createElement("form");
  const input = d.doc.createElement("input");
  input.type = "text";
  input.name = "code";
  input.autocomplete = "off";
  input.spellcheck = false;
  input.setAttribute("autocapitalize", "off");
  input.setAttribute("aria-label", WORDS.field);
  input.placeholder = WORDS.field;
  const go = d.doc.createElement("button");
  go.type = "submit";
  go.textContent = WORDS.open;
  form.append(input, go);
  const ask = (words: string) => {
    say(d.doc, words, [form]);
    input.focus();
  };
  form.addEventListener("submit", (e) => {
    e.preventDefault();
    const code = codeOfInput(input.value);
    if (code === null) {
      ask(WORDS.notACode);
      return;
    }
    d.doc.cookie = keepText(gate, code);
    if (cookieValue(d.doc.cookie, gate.cookie) !== code) {
      say(d.doc, WORDS.notKept);
      return;
    }
    void refused(d).then((no) => {
      if (no) ask(WORDS.notOpened);
      else d.loc.replace(app);
    });
  });
  ask(held === null || held === "" ? WORDS.startAsk : WORDS.startRefused);
  return "asks";
}

/** The page. */
export async function run(d: PassDeps): Promise<Outcome> {
  const code = codeOfFragment(d.loc.hash);
  // the code leaves the address and the history before anything else can fail
  if (d.loc.hash !== "") d.history.replaceState(null, "", d.loc.pathname + d.loc.search);
  const starting = new URLSearchParams(d.loc.search).has("start");
  const gate = await readGate(d);
  if (gate === "none") {
    if (starting) {
      d.loc.replace(new URL("../", d.loc.href).href);
      return "started";
    }
    say(d.doc, WORDS.ungated, [openLink(d)]);
    return "ungated";
  }
  if (gate === null) {
    // the reload it asks for, a button away
    const again = d.doc.createElement("button");
    again.type = "button";
    again.textContent = WORDS.reload;
    again.addEventListener("click", () => {
      d.loc.replace(d.loc.href);
    });
    say(d.doc, WORDS.unread, [again]);
    return "unread";
  }
  if (code === null && starting) return start(d, gate);
  if (code === null) {
    const forget = d.doc.createElement("button");
    forget.type = "button";
    forget.textContent = WORDS.forget;
    forget.addEventListener("click", () => {
      d.doc.cookie = forgetText(gate);
      say(d.doc, WORDS.forgotten);
    });
    say(d.doc, WORDS.noLink, cookieValue(d.doc.cookie, gate.cookie) === null ? [] : [forget]);
    return "no-link";
  }
  d.doc.cookie = keepText(gate, code);
  if (cookieValue(d.doc.cookie, gate.cookie) !== code) {
    say(d.doc, WORDS.notKept);
    return "not-kept";
  }
  d.loc.replace(new URL("../", d.loc.href).href);
  return "kept";
}
