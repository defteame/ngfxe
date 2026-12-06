// SPDX-License-Identifier: MPL-2.0
// @vitest-environment happy-dom
// A download (../src/download.ts): a hidden link clicked under the file's name, gone from the page at once, its object
// URL released a minute later.

import { afterEach, expect, test, vi } from "vitest";

import { saveDownload } from "../src/download.ts";

afterEach(() => {
  vi.useRealTimers();
  vi.restoreAllMocks();
});

test("clicks a link to the file's object URL under its name, then releases the URL", () => {
  vi.useFakeTimers();
  const made = vi.spyOn(URL, "createObjectURL").mockReturnValue("blob:made");
  const released = vi.spyOn(URL, "revokeObjectURL").mockImplementation(() => undefined);
  const clicked: { href: string; download: string; hidden: boolean; attached: boolean }[] = [];
  vi.spyOn(HTMLAnchorElement.prototype, "click").mockImplementation(function (this: HTMLAnchorElement) {
    clicked.push({
      href: this.href,
      download: this.download,
      hidden: this.hidden === true,
      attached: this.isConnected,
    });
  });
  saveDownload("phone.zip", new Blob(["x"]));
  expect(made).toHaveBeenCalledOnce();
  expect(clicked).toEqual([{ href: "blob:made", download: "phone.zip", hidden: true, attached: true }]);
  expect(document.querySelector("a")).toBeNull();
  expect(released).not.toHaveBeenCalled();
  vi.advanceTimersByTime(60_000);
  expect(released).toHaveBeenCalledWith("blob:made");
});

test("does nothing where the page cannot make object URLs", () => {
  vi.stubGlobal("URL", { ...URL, createObjectURL: undefined });
  try {
    expect(() => {
      saveDownload("x.bin", new Blob(["x"]));
    }).not.toThrow();
  } finally {
    vi.unstubAllGlobals();
  }
});
