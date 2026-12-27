// SPDX-License-Identifier: MPL-2.0
// The storage worker appends at the length it reads, acknowledges after close, and never retries
// an operation that could already have changed the file.

import { afterEach, describe, expect, it, vi } from "vitest";

import { append, type Answer, type Append } from "../src/worker/append.ts";
import { startWriter } from "../src/worker/writer.ts";

function file(fail?: "open" | "partial" | "flush") {
  const calls: string[] = [];
  const saved = [0xff, 0];
  const handle = {
    getSize() {
      calls.push("size");
      return saved.length;
    },
    write(bytes: Uint8Array, { at }: { at: number }) {
      calls.push("write");
      expect(at).toBe(saved.length);
      const size = fail === "partial" ? 1 : bytes.length;
      saved.push(...bytes.subarray(0, size));
      return size;
    },
    flush() {
      calls.push("flush");
      if (fail === "flush") throw new DOMException("flush failed", "NoModificationAllowedError");
    },
    close() {
      calls.push("close");
    },
  };
  const request: Append = {
    id: 1,
    bytes: new Uint8Array([0, 1, 0xff]),
    file: {
      createSyncAccessHandle() {
        calls.push("open");
        if (fail === "open") return Promise.reject(new DOMException("held", "NoModificationAllowedError"));
        return Promise.resolve(handle);
      },
    },
  };
  return { request, calls, saved };
}

describe("a storage worker append", () => {
  it("appends each byte once and flushes before it closes", async () => {
    const { request, calls, saved } = file();
    expect(await append(request)).toEqual({ id: 1 });
    expect(calls).toEqual(["open", "size", "write", "flush", "close"]);
    expect(await append({ ...request, id: 2, bytes: new Uint8Array([0x41]) })).toEqual({ id: 2 });
    expect(saved).toEqual([0xff, 0, 0, 1, 0xff, 0x41]);
  });

  it.each(["NoModificationAllowedError", "InvalidStateError"])(
    "takes WebKit's and Chrome's %s for a held file",
    async (name) => {
      const request: Append = {
        id: 1,
        bytes: new Uint8Array([0]),
        file: { createSyncAccessHandle: () => Promise.reject(new DOMException("held", name)) },
      };
      expect((await append(request)).error).toEqual({ message: "held", opening: true, held: true });
    },
  );

  it("allows a retry only when the open itself found the file held", async () => {
    const { request, calls, saved } = file("open");
    expect((await append(request)).error).toEqual({ message: "held", opening: true, held: true });
    expect(calls).toEqual(["open"]);
    expect(saved).toEqual([0xff, 0]);
  });

  it("leaves a partial write as the local store would", async () => {
    const { request, calls, saved } = file("partial");
    expect((await append(request)).error).toEqual({
      message: "wrote 1 of 3 bytes (the origin's quota?)",
      opening: false,
      held: false,
    });
    expect(calls).toEqual(["open", "size", "write", "close"]);
    expect(saved).toEqual([0xff, 0, 0]);
  });

  it("closes after a failed flush without retrying the write", async () => {
    const { request, calls, saved } = file("flush");
    expect((await append(request)).error).toEqual({ message: "flush failed", opening: false, held: false });
    expect(calls).toEqual(["open", "size", "write", "flush", "close"]);
    expect(saved).toEqual([0xff, 0, 0, 1, 0xff]);
  });
});

function client() {
  const scope: Parameters<typeof startWriter>[0] = {};
  const port = {
    postMessage: vi.fn(),
    terminate: vi.fn(),
    onmessage: (_event: { data: Answer | "ready" }) => undefined,
    onmessageerror: () => undefined,
  };
  startWriter(scope, () => port as unknown as Worker);
  expect(scope.ngfxeAppend).toBeUndefined();
  const answer = (data: Answer | "ready") => port.onmessage({ data });
  answer("ready");
  const target = {} as FileSystemFileHandle;
  const send = (bytes = new Uint8Array([1, 2])) => scope.ngfxeAppend?.(target, bytes, 30_000);
  return { port, answer, send, target };
}

describe("the core's storage requests", () => {
  afterEach(() => vi.useRealTimers());

  it("transfers the byte copy, keeping each answer with its request", async () => {
    const { port, answer, send, target } = client();
    const bytes = new Uint8Array([33, 0]);
    const a = send(bytes);
    const b = send();
    expect(port.postMessage).toHaveBeenNthCalledWith(1, { id: 1, file: target, bytes }, [bytes.buffer]);
    answer({ id: 2 });
    await expect(b).resolves.toBeUndefined();
    answer({ id: 1, error: { message: "held", opening: true, held: true } });
    await expect(a).rejects.toMatchObject({ message: "held", opening: true, held: true });
  });

  it("allows a local append if the host cannot clone the file", () => {
    const { port, send } = client();
    port.postMessage.mockImplementation(() => {
      throw new DOMException("unsupported", "DataCloneError");
    });
    expect(send()).toBeUndefined();
  });

  it("disables an unresponsive worker and ignores a late answer", async () => {
    vi.useFakeTimers();
    const { port, answer, send } = client();
    const first = send();
    const second = send();
    vi.advanceTimersByTime(30_000);
    answer({ id: 1 });
    await expect(first).rejects.toMatchObject({ opening: false, held: false });
    await expect(second).rejects.toMatchObject({ opening: false, held: false });
    expect(port.terminate).toHaveBeenCalledTimes(1);
    expect(send()).toBeUndefined();
    expect(port.postMessage).toHaveBeenCalledTimes(2);
  });

  it("rejects a lost reply without transferring the data again", async () => {
    const { port, send } = client();
    const a = send();
    port.onmessageerror();
    await expect(a).rejects.toThrow("could not be read");
    expect(send()).toBeUndefined();
    expect(port.postMessage).toHaveBeenCalledTimes(1);
  });
});
