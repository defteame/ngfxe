// SPDX-License-Identifier: MPL-2.0
// e2e.mjs's `links-reach` scene: when a page reaches for this computer. Every port `ngfxe bridge` may have is watched, and
// its connections counted. The page is opened, a phone made, its configuration opened at PC tools, the phone started and
// PC tools shown beside it: nothing reaches any of them. The FBUS cable turned on: the page tries the ports in order, past
// a program that hangs up and a web server that says 404, to the bridge on the third, and never tries the fourth. Then
// another port is typed for the PC tool, and the page does the same again; not before the bridge listens at the first,
// or the page would leave its first round where it was. A PC tool then gets the phone's ACK through the bridge.
//
// `--ports A,B,C,D` are the bridge's ports (`ngfxe_site_policy::BRIDGE_PORTS`), `--bridge-at C` the one a real bridge has
// (`tests/tests/web_app.rs` runs it and asks it how many pages came).
import { createServer } from "node:net";

import { sleep, until } from "../../../../../tools/browser/cdp.mjs";
import { configure, linkAt, linkSwitched, menuSection, powerOn, reveal, saveConfig, state } from "./drive.mjs";
import { fbusFrame, freePort, tcpClient } from "./links.mjs";

/** The scene, over the harness's `h`. */
export function linksReachScenes(h) {
  return { test_links_reach: () => linksReach(h) };
}

/** A server on `port` that counts who connects, and answers with `say` (null: hangs up). */
async function watched(port, say) {
  const at = { port, came: 0, close: () => {} };
  const s = createServer((c) => {
    at.came++;
    c.on("error", () => {});
    if (say === null) c.destroy();
    else c.once("data", () => c.end(say));
  });
  await new Promise((ok, fail) => {
    s.once("error", fail);
    s.listen(port, "127.0.0.1", ok);
  });
  at.close = () => s.close();
  return at;
}

async function linksReach({ page, importDie, opt }) {
  const ports = opt("--ports").split(",").map(Number);
  const bridge = Number(opt("--bridge-at"));
  const web = "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
  const seen = [];
  for (const [i, port] of ports.entries()) if (port !== bridge) seen.push(await watched(port, i === 1 ? web : null));
  const count = () => Object.fromEntries(seen.map((w) => [w.port, w.came]));
  const { b, p, errors } = await page();
  const quiet = {};
  const line = () => p.eval(`document.querySelector('[data-link-line="fbus"]')?.innerText ?? null`);
  try {
    // Chrome asks nobody here, but calls the permission "prompt": the page then takes a port that holds on for 0.3 s,
    // as on a full PC, for a question not answered, and stops. With the permission given it goes on to the next port
    const permission = { name: "loopback-network" };
    const origin = await p.eval("location.origin");
    await b.cdp.send("Browser.setPermission", { permission, setting: "granted", origin });
    await importDie(p);
    quiet.made = count();
    await configure(p);
    await reveal(p, '[data-link-switch="fbus"]');
    await sleep(1000);
    quiet.configured = count();
    await saveConfig(p);
    await powerOn(p, 1);
    await menuSection(p, "config");
    await reveal(p, '[data-link-switch="fbus"]');
    await sleep(5000);
    quiet.running = count();
    const before = (await state(p)).phone.steps;
    // the bridge listens for a PC tool, at an address that ends in `at`
    const listens = (at, what) =>
      until(
        async () => {
          const t = await line();
          return t !== null && t.startsWith("Waiting for a PC tool on ") && t.endsWith(at) ? t : null;
        },
        30000,
        what,
      ).catch(async (e) => {
        throw new Error(`${e.message}; it says: ${await line()}; came: ${JSON.stringify(count())}`);
      });
    const tool = await freePort();
    await linkSwitched(p, "fbus");
    await listens("", "the link waiting at the port it came with");
    await linkAt(p, "fbus", tool);
    const said = await listens(`:${tool}`, "the link waiting for a PC tool");
    const c = await tcpClient(tool, 5000);
    const got = [];
    c.on("data", (d) => got.push(...d));
    let sent = 0;
    await until(
      async () => {
        for (let i = 0; i + 7 <= got.length; i++)
          if (got[i] === 0x1e && got[i + 3] === 0x7f && got[i + 6] === 0xd1) return true;
        c.write(fbusFrame(0xd1, [0x00, 0x01, 0x00, 0x03, 0x00], 0x40 + (sent++ % 8)));
        await sleep(2000);
        return null;
      },
      240000,
      "the phone's ACK of the version request",
    );
    c.destroy();
    const after = (await state(p)).phone;
    const came = count();
    const none = (n) => Object.values(n).every((x) => x === 0);
    const [first, second, , last] = ports;
    return {
      ok:
        none(quiet.made) &&
        none(quiet.configured) &&
        none(quiet.running) &&
        // once as the link came on, once more as its port was typed
        came[first] === 2 &&
        came[second] === 2 &&
        came[last] === 0 &&
        after.state === "running" &&
        after.steps > before &&
        errors.length === 0,
      quiet,
      came,
      said,
      errors,
    };
  } finally {
    await b.close();
    for (const w of seen) w.close();
  }
}
