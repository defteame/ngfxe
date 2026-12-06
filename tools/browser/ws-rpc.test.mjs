// SPDX-License-Identifier: MPL-2.0
// Tests of the drivers' WebSocket client (`./ws-rpc.mjs`) in each protocol, over a socket of the test's own: sessions,
// error shapes, events, and a closed connection. The CDP deadlines and the hang watcher's hooks are tested in
// `cdp.test.mjs` and `hangwatch.test.mjs`.
import assert from "node:assert/strict";
import { test } from "node:test";

import { Bidi } from "./bidi.mjs";
import { Cdp } from "./cdp.mjs";

/// A client over a socket that records what is sent and answers only when told.
function over(client) {
  const sent = [];
  client.ws = {
    send: (text) => {
      sent.push(JSON.parse(text));
    },
    close: () => {},
  };
  return sent;
}

test("each protocol's request: the DevTools' with its session, BiDi's without", () => {
  const cdp = new Cdp("ws://unused");
  const a = over(cdp);
  void cdp.send("Page.navigate", { url: "about:blank" }, "s1", { deadline: 0 });
  assert.deepEqual(a, [{ id: 1, method: "Page.navigate", params: { url: "about:blank" }, sessionId: "s1" }]);
  const bidi = new Bidi("ws://unused");
  const b = over(bidi);
  void bidi.send("browsingContext.getTree", { maxDepth: 0 });
  assert.deepEqual(b, [{ id: 1, method: "browsingContext.getTree", params: { maxDepth: 0 } }]);
});

test("each protocol's error in its own shape, a result as it came", async () => {
  const cdp = new Cdp("ws://unused");
  const a = over(cdp);
  const failed = cdp.send("Runtime.evaluate", {}, "s1", { deadline: 0 });
  cdp.dispatch({ id: a[0].id, error: { code: -32000, message: "Cannot find context" } });
  await assert.rejects(failed, { message: "Runtime.evaluate: Cannot find context" });
  const bidi = new Bidi("ws://unused");
  const b = over(bidi);
  const refused = bidi.send("script.evaluate", {});
  bidi.dispatch({ id: b[0].id, type: "error", error: "no such frame", message: "context gone" });
  await assert.rejects(refused, { message: "script.evaluate: no such frame: context gone" });
  const answered = bidi.send("session.new", {});
  bidi.dispatch({ id: b[1].id, type: "success", result: { capabilities: {} } });
  assert.deepEqual(await answered, { capabilities: {} });
  assert.equal(bidi.pending.size, 0);
});

test("a BiDi call waits for its answer; an event goes to every listener", async () => {
  const bidi = new Bidi("ws://unused");
  const b = over(bidi);
  const heard = [];
  const off = bidi.on((m) => heard.push(m.method));
  bidi.on((m) => heard.push(`again ${m.method}`));
  const p = bidi.send("browsingContext.navigate", { url: "about:blank" });
  await new Promise((ok) => setTimeout(ok, 50));
  assert.equal(bidi.pending.size, 1, "no deadline: still waiting");
  bidi.dispatch({ type: "event", method: "log.entryAdded", params: {} });
  off();
  bidi.dispatch({ type: "event", method: "browsingContext.load", params: {} });
  bidi.dispatch({ id: b[0].id, type: "success", result: {} });
  assert.deepEqual(await p, {});
  assert.deepEqual(heard, ["log.entryAdded", "again log.entryAdded", "again browsingContext.load"]);
});

test("the connection closing fails whatever waits, in the protocol's words", async () => {
  for (const [client, words] of [
    [new Cdp("ws://unused"), "DevTools"],
    [new Bidi("ws://unused"), "BiDi"],
  ]) {
    over(client);
    const p = client.send("browser.close", {});
    // the socket's close (a browser gone), as `open` sets it up
    client.lost();
    await assert.rejects(p, { message: `browser.close: the browser's ${words} connection closed` });
    await assert.rejects(client.send("session.end", {}), {
      message: `session.end: the browser's ${words} connection closed`,
    });
  }
});
