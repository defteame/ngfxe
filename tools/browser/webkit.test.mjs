// SPDX-License-Identifier: MPL-2.0
// Tests of `./webkit.mjs`'s console lines: a request that came to nothing kept apart from the page's own errors, by the
// words of WebKit 27.2. No browser is started.
import assert from "node:assert/strict";
import { test } from "node:test";

import { consoleLine } from "./webkit.mjs";

const OWN = "http://127.0.0.1:27187";
const line = (text) => consoleLine("error", text, OWN);

test("a file that didn't come, or that another site doesn't let the page read, is the network's", () => {
  for (const text of [
    "Failed to load resource: the server responded with a status of 404 (Not Found)",
    "Refused to connect to https://example.com/a.json because it does not appear in the connect-src directive",
    "Origin http://127.0.0.1:27187 is not allowed by Access-Control-Allow-Origin. Status code: 200",
    "Fetch API cannot load https://example.com/registry.json due to access control checks.",
    "XMLHttpRequest cannot load https://example.com/registry.json due to access control checks.",
    // another port is another site
    "Fetch API cannot load http://127.0.0.1:271/a.json due to access control checks.",
  ]) {
    assert.equal(line(text), `network: ${text}`);
  }
});

test("a file that failed to load is named, and only there", () => {
  const [file, lost] = [`${OWN}/app/skins/a.json`, "Failed to load resource: a server with that name is not found."];
  assert.equal(consoleLine("error", lost, OWN, file), `network: ${lost} ${file}`);
  assert.equal(consoleLine("error", "TypeError: no", OWN, file), "console.error: TypeError: no");
});

test("the page's own errors stay its own, a file of its own site refused among them", () => {
  for (const text of [
    "Fetch API cannot load http://127.0.0.1:27187/app/env.json due to access control checks.",
    "the phone stopped: Fetch API cannot load https://example.com/a due to access control checks.",
    "TypeError: undefined is not an object",
  ]) {
    assert.equal(line(text), `console.error: ${text}`);
  }
  assert.equal(consoleLine("log", "ready", OWN), "console.log: ready");
});
