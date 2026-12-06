// SPDX-License-Identifier: MPL-2.0
// @vitest-environment happy-dom
// The emulator's page in its desktop window (../src/desktop.ts): the monitor's raw DPI and where the program keeps its
// data are asked of the emulator's shell; in a browser, none.

import { clearMocks, mockIPC } from "@tauri-apps/api/mocks";
import { afterEach, expect, test } from "vitest";

import { asDataHome, dataHome, keepData, monitorDpi } from "../src/desktop.ts";

afterEach(() => {
  clearMocks();
  delete (window as { __TAURI_INTERNALS__?: unknown }).__TAURI_INTERNALS__;
});

test("the monitor's raw DPI is asked of the shell, and is none in a browser or where it is not known", async () => {
  expect(await monitorDpi(() => Promise.resolve(109))).toBeNull();
  mockIPC(() => null);
  const asked: string[] = [];
  const answer = (dpi: unknown) => (command: string) => {
    asked.push(command);
    return Promise.resolve(dpi);
  };
  expect(await monitorDpi(answer(109))).toBe(109);
  expect(await monitorDpi(answer(null))).toBeNull();
  expect(await monitorDpi(answer("109"))).toBeNull();
  expect(await monitorDpi(() => Promise.reject(new Error("no such command")))).toBeNull();
  expect(asked).toEqual(["monitor_dpi", "monitor_dpi", "monitor_dpi"]);
});

test("where the desktop app keeps its data is asked of the shell, and a portable copy's setting changed", async () => {
  const beside = {
    place: "beside",
    folder: "D:/ngfxe/data",
    portable: true,
    keep: "beside",
    next: "beside",
    why: null,
  };
  expect(await dataHome(() => Promise.resolve(beside))).toBeNull();
  mockIPC(() => null);
  const asked: [string, Record<string, unknown>][] = [];
  const shell = (answer: unknown) => (command: string, args: Record<string, unknown>) => {
    asked.push([command, args]);
    return Promise.resolve(answer);
  };
  expect(await dataHome(shell(beside))).toEqual(beside);
  expect(await dataHome(shell({ place: "elsewhere", folder: "x", portable: false }))).toBeNull();
  expect(await dataHome(() => Promise.reject(new Error("no such command")))).toBeNull();
  expect(await keepData("user", shell({ ...beside, next: "user" }))).toEqual({ ...beside, next: "user" });
  await expect(keepData("user", () => Promise.reject(new Error("cannot write")))).rejects.toThrow("cannot write");
  expect(asked).toEqual([
    ["data_home", {}],
    ["data_home", {}],
    ["data_home_keep", { keep: "user" }],
  ]);
  expect(asDataHome({ place: "user", folder: "C:/u", portable: false, keep: "x", next: null })).toEqual({
    place: "user",
    folder: "C:/u",
    portable: false,
    keep: null,
    next: null,
    why: null,
  });
});
