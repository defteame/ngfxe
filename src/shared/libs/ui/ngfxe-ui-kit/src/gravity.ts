// SPDX-License-Identifier: MPL-2.0
// The device's sense of down and of how it is moved: the one reader of the browser's orientation and motion sensors, and
// the one place that asks for them.
//
// The sensor's angles (`deviceorientation`) keep the device's own axes, whatever the system does with the window, and
// come without a question on most devices. iOS gives them to a page only once the person has allowed it, asked from a
// tap (`askGravity`), and forgets the answer with the browser's run; until then, and on a device without a sensor,
// nothing is ever said. The motion (`devicemotion`) is asked for the same way (`askMotion`).

import type { Down } from "./turn";

/** Down, by the sensor's two angles that gravity shows in, degrees (`DeviceOrientationEvent`); null without them. */
export function downOf({ beta, gamma }: { beta: number | null; gamma: number | null }): Down | null {
  if (beta === null || gamma === null) return null;
  const [b, g] = [(beta * Math.PI) / 180, (gamma * Math.PI) / 180];
  return { x: Math.cos(b) * Math.sin(g), y: -Math.sin(b), z: -Math.cos(b) * Math.cos(g) };
}

/** Calls `f` with each reading and its time, ms; returns its removal. */
export function followGravity(f: (down: Down, at: number) => void, win: Window = window): () => void {
  const on = (e: DeviceOrientationEvent) => {
    const down = downOf(e);
    if (down !== null) f(down, e.timeStamp);
  };
  win.addEventListener("deviceorientation", on);
  return () => {
    win.removeEventListener("deviceorientation", on);
  };
}

/** iOS's own question, which it answers only from a tap. */
type Asked = { requestPermission?: () => Promise<string> } | undefined;
type Sensor = "DeviceOrientationEvent" | "DeviceMotionEvent";
const question = (win: Window, sensor: Sensor = "DeviceOrientationEvent") =>
  (win as unknown as Partial<Record<Sensor, Asked>>)[sensor]?.requestPermission;

/** The person has allowed it since the page was opened. */
let given = false;

/** Whether the page must ask before it has the sensor (iOS), and has not been given it yet. */
export const gravityAsks = (win: Window = window): boolean => question(win) !== undefined && !given;

/** How long a sensor that was allowed has to say something, ms: one that says nothing is none. */
const FIRST_READING_MS = 1000;

const reads = (win: Window): Promise<boolean> =>
  new Promise((done) => {
    const end = (has: boolean) => {
      stop();
      win.clearTimeout(timer);
      done(has);
    };
    const stop = followGravity(() => {
      end(true);
    }, win);
    const timer = win.setTimeout(() => {
      end(false);
    }, FIRST_READING_MS);
  });

/** Asks for the sensor, from a tap; whether the page has it. True at once where nobody is asked. */
export async function askGravity(win: Window = window): Promise<boolean> {
  const ask = question(win);
  if (ask === undefined) return true;
  try {
    given = (await ask()) === "granted" && (await reads(win));
  } catch {
    given = false;
  }
  return given;
}

/** Whether this browser tells how the device is moved. */
export const motionOffered = (win: Window = window): boolean => "DeviceMotionEvent" in win;

/** Asks for the motion sensor, from a tap; whether the page has it. True at once where nobody is asked. */
export async function askMotion(win: Window = window): Promise<boolean> {
  const ask = question(win, "DeviceMotionEvent");
  if (ask === undefined) return true;
  try {
    return (await ask()) === "granted";
  } catch {
    return false;
  }
}

/** Calls `f` with each reading of the device's acceleration along its short side, m/s², 0 without one; returns its
 *  removal. */
export function followMotion(f: (sideways: number) => void, win: Window = window): () => void {
  const on = (e: DeviceMotionEvent) => {
    f(e.acceleration?.x ?? e.accelerationIncludingGravity?.x ?? 0);
  };
  win.addEventListener("devicemotion", on);
  return () => {
    win.removeEventListener("devicemotion", on);
  };
}
