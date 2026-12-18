// SPDX-License-Identifier: MPL-2.0
// The hook used by ngfxe-app-shell's web store. An undefined return means no request was sent.
// After dispatch the outcome belongs to the worker. Repeating a lost request might append twice.

import type { Answer } from "./append.ts";

type Send = (file: FileSystemFileHandle, bytes: Uint8Array<ArrayBuffer>, timeout: number) => Promise<void> | undefined;
interface Scope {
  ngfxeAppend?: Send;
}

/** A separate worker if the host permits it. Until it is ready, the core opens files itself. */
export function startWriter(
  scope: Scope = globalThis as unknown as Scope,
  spawn: () => Worker = () =>
    new Worker(new URL("../worker-append.ts", import.meta.url), { type: "module", name: "ngfxe storage" }),
): void {
  let writer: Worker;
  try {
    writer = spawn();
  } catch {
    return;
  }
  const pending = new Map<number, (error?: Answer["error"]) => void>();
  let next = 0;
  let stopped = false;
  function stop(message: string): void {
    if (stopped) return;
    stopped = true;
    delete scope.ngfxeAppend;
    writer.terminate();
    for (const finish of pending.values()) finish({ message, opening: false, held: false });
    pending.clear();
  }
  const send: Send = (file, bytes, timeout) => {
    if (stopped) return undefined;
    const id = ++next;
    try {
      // The store has copied the bytes out of WebAssembly memory. Transfer that copy alone.
      writer.postMessage({ id, file, bytes }, [bytes.buffer]);
    } catch {
      // A browser unable to clone this file handle has not queued the write.
      return undefined;
    }
    return new Promise<void>((resolve, reject) => {
      const timer = setTimeout(() => stop(`the browser did not answer in ${timeout / 1000} s`), timeout);
      pending.set(id, (error) => {
        clearTimeout(timer);
        if (error) reject(Object.assign(new Error(error.message), error));
        else resolve();
      });
    });
  };
  writer.onmessage = ({ data }: MessageEvent<Answer | "ready">) => {
    if (stopped) return;
    if (data === "ready") {
      scope.ngfxeAppend = send;
      return;
    }
    const finish = pending.get(data.id);
    pending.delete(data.id);
    finish?.(data.error);
  };
  writer.onmessageerror = () => stop("the storage worker's reply could not be read");
  writer.onerror = (event) => {
    event.preventDefault();
    stop(event.message || "the storage worker stopped");
  };
}
