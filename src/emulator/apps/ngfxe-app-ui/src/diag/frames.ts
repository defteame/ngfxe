// SPDX-License-Identifier: MPL-2.0
// The page's frames before a beat, as the collector reports them (`./beat.ts`): a requestAnimationFrame loop run for a
// window only (`sample`: the collector's second before every other beat), writing each frame's interval into a fixed
// ring (no allocation per frame), and the browser's long tasks between two beats (a PerformanceObserver of `longtask`,
// where the browser has one). At a beat: the frames per second, the 95th percentile of the intervals and how many took
// over 50 ms, over the window (its length: `frames_ms`), and the long tasks' count and time; then all of it from zero.
// A loop never stopped would keep the page rendering every frame where it would rest between its screen's updates:
// measured on the 3220's page, a third more main-thread work and two and a half times the style recalculations. A
// hidden page draws no frame: its interval since the last one is dropped, not counted as a stall.

/** The intervals kept between two beats at most (ten seconds at 120 Hz, and more). */
export const RING = 2048;

/** A frame over this many milliseconds is counted apart. */
export const SLOW_MS = 50;

/** An interval longer than this is a page that was away (hidden, frozen), not a frame. */
const AWAY_MS = 1000;

/** What the frames were since the last read. */
export interface FrameStats {
  /** The time the frames were sampled over, ms. */
  frames_ms: number;
  fps: number;
  frame_p95_ms: number;
  frames_over_50: number;
  long_tasks: number;
  long_task_ms: number;
}

/** The clock and the frame callback the loop uses (the page's own, or a test's). */
export interface FrameHost {
  now(): number;
  raf(cb: (t: number) => void): number;
  cancel(id: number): void;
}

/** The frames' recorder. */
export class Frames {
  private readonly ring = new Float32Array(RING);
  private readonly scratch = new Float32Array(RING);
  private n = 0;
  private last = -1;
  private since: number;
  private id = 0;
  private running = false;
  /** When the window being sampled ends (the page's clock); its frames are counted until then. */
  private until = 0;
  private sampled = 0;
  private longTasks = 0;
  private longTaskMs = 0;
  private observer: PerformanceObserver | null = null;
  private readonly tick = (t: number): void => {
    if (!this.running) return;
    if (this.last >= 0) {
      const d = t - this.last;
      if (d > 0 && d < AWAY_MS) {
        this.ring[this.n % RING] = d;
        this.n++;
        this.sampled += d;
      }
    }
    this.last = t;
    // the window over: no frame asked for again until the next
    if (t >= this.until) {
      this.running = false;
      this.last = -1;
      return;
    }
    this.id = this.host.raf(this.tick);
  };

  private readonly host: FrameHost;

  constructor(host: FrameHost) {
    this.host = host;
    this.since = host.now();
  }

  /** Starts the long tasks' observer (where the browser has one); the frames are sampled by [`Frames.sample`]. */
  start(): void {
    this.since = this.host.now();
    if (this.observer !== null) return;
    try {
      if (typeof PerformanceObserver === "function" && PerformanceObserver.supportedEntryTypes.includes("longtask")) {
        this.observer = new PerformanceObserver((list) => {
          for (const e of list.getEntries()) {
            this.longTasks++;
            this.longTaskMs += e.duration;
          }
        });
        this.observer.observe({ type: "longtask", buffered: false });
      }
    } catch {
      this.observer = null;
    }
  }

  /** Samples the frames for `ms` from now (a window under way runs to its end). */
  sample(ms: number): void {
    if (this.running) return;
    this.running = true;
    this.last = -1;
    this.until = this.host.now() + ms;
    this.id = this.host.raf(this.tick);
  }

  /** Stops the loop and the observer. */
  stop(): void {
    this.running = false;
    this.host.cancel(this.id);
    this.observer?.disconnect();
    this.observer = null;
  }

  /** The frames since the last read, and a new count from now. */
  read(): FrameStats {
    const now = this.host.now();
    const count = Math.min(this.n, RING);
    let over = 0;
    let sum = 0;
    for (let i = 0; i < count; i++) {
      const d = this.ring[i] ?? 0;
      this.scratch[i] = d;
      sum += d;
      if (d > SLOW_MS) over++;
    }
    const sorted = this.scratch.subarray(0, count).sort();
    const p95 = count > 0 ? (sorted[Math.min(count - 1, Math.floor(count * 0.95))] ?? 0) : 0;
    // the frames per second over the time the frames covered (a hidden stretch is no time the page drew)
    const covered = sum > 0 ? sum : now - this.since;
    const stats: FrameStats = {
      frames_ms: Math.round(this.sampled),
      fps: covered > 0 ? (count * 1000) / covered : 0,
      frame_p95_ms: p95,
      frames_over_50: over,
      long_tasks: this.longTasks,
      long_task_ms: Math.round(this.longTaskMs),
    };
    this.n = 0;
    this.sampled = 0;
    this.since = now;
    this.longTasks = 0;
    this.longTaskMs = 0;
    return stats;
  }
}
