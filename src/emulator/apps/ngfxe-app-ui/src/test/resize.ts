// SPDX-License-Identifier: MPL-2.0
// A ResizeObserver whose deliveries a test makes: the tests' page lays nothing out, so none of its own sees a size.

import { act } from "@testing-library/react";
import { vi } from "vitest";

/** The fake observer: every one made, and what each observes. */
export class Watcher {
  static all: Watcher[] = [];
  /** Each element observed, by the box of it that is. */
  readonly els = new Map<Element, ResizeObserverBoxOptions>();
  readonly tell: ResizeObserverCallback;
  constructor(tell: ResizeObserverCallback) {
    this.tell = tell;
    Watcher.all.push(this);
  }
  observe(e: Element, { box = "content-box" }: ResizeObserverOptions = {}) {
    this.els.set(e, box);
  }
  unobserve(e: Element) {
    this.els.delete(e);
  }
  disconnect() {
    this.els.clear();
  }
}

/** The fake in the page's place, with no observer made yet: a test's `beforeEach`. */
export function watchResizes(): void {
  Watcher.all = [];
  vi.stubGlobal("ResizeObserver", Watcher);
}

/** Every observer that observes something told, as a browser tells them after a layout. */
export function deliver(): void {
  for (const w of Watcher.all) if (w.els.size > 0) w.tell([], w);
}

/** The deliveries made inside `act`. */
export function resized(): void {
  act(() => {
    deliver();
  });
}
