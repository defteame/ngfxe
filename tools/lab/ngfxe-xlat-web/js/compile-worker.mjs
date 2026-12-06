// SPDX-License-Identifier: MPL-2.0
// The second worker that compiles the executor's modules (a measurement: compiling off the thread that runs the
// machine). It receives `{ t, bytes }`, compiles, and posts `{ t, module }` back: a WebAssembly.Module is serialisable
// between workers of one agent cluster, so the module's instance -- which needs the core's memory, not shared without
// SharedArrayBuffer -- is made where the core runs. A browser's dedicated worker and Node's worker_threads both run it.

const port =
  typeof self !== "undefined" && typeof self.postMessage === "function"
    ? { on: (f) => (self.onmessage = (e) => f(e.data)), post: (m) => self.postMessage(m) }
    : await (async () => {
        const { parentPort } = await import("node:worker_threads");
        return { on: (f) => parentPort.on("message", f), post: (m) => parentPort.postMessage(m) };
      })();

port.on(async ({ t, bytes }) => {
  try {
    const module = await WebAssembly.compile(bytes);
    port.post({ t, module });
  } catch {
    port.post({ t, module: null });
  }
});
