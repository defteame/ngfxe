// SPDX-License-Identifier: MPL-2.0
// Phones' folders looked at in a browser's files (./folders.ts): gone where each is missing, and never said to be where
// one is there or the files could not be read.

import { describe, expect, it } from "vitest";

import { foldersGone, type Folder } from "./folders";

/** A browser's files with the folders `paths`; one of `fails` cannot be read. */
function files(paths: string[], fails: string[] = []): () => Promise<Folder> {
  const at = (path: string): Folder => ({
    getDirectoryHandle(name) {
      const p = path === "" ? name : `${path}/${name}`;
      if (fails.includes(p)) return Promise.reject(new DOMException("held", "InvalidStateError"));
      return paths.some((x) => x === p || x.startsWith(`${p}/`))
        ? Promise.resolve(at(p))
        : Promise.reject(new DOMException("no such folder", "NotFoundError"));
    },
  });
  return () => Promise.resolve(at(""));
}

describe("phones' folders in the browser's files", () => {
  it("are gone where none is there, the folder of them all missing or not", async () => {
    expect(await foldersGone(["phone:a", "phone:b"], files([]))).toBe(true);
    expect(await foldersGone(["phone:a", "phone:b"], files(["phones/c", "images/a"]))).toBe(true);
  });

  it("are not where one is there, whatever the list said", async () => {
    expect(await foldersGone(["phone:a", "phone:b"], files(["phones/b"]))).toBe(false);
  });

  it("are not said to be where the browser cannot say", async () => {
    expect(await foldersGone(["phone:a"], files([], ["phones"]))).toBe(false);
    expect(await foldersGone(["phone:a"], () => Promise.resolve(null))).toBe(false);
    expect(await foldersGone(["phone:a"], () => Promise.reject(new Error("no storage")))).toBe(false);
    // an image's key names no phone's folder
    expect(await foldersGone(["images/a.nor"], files([]))).toBe(false);
  });
});
