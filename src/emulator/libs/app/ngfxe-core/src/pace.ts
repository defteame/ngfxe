// SPDX-License-Identifier: MPL-2.0
// The phone's pace as the page asked for it: paused or running, at full speed or in real time. The page asks (`pause`,
// `resume`, `full_speed`) and the core answers with a status once the machine has taken the command, but a status
// already in flight when the page asked still reports the old pace. Followed, it would show the pace just left, and a
// toggle decided from it would repeat the command it meant to undo.
//
// So the client keeps what it asked. The core reports a flag's change once per command that changed it, in the order
// sent; `Pace` counts the changes asked for and not reported, and every status the client passes on shows the pace
// asked for until the core's reports catch up. After that it follows the core again, so a pace the core changed by
// itself is followed too.

import type { PhoneCommand, PhoneStatus } from "./generated/protocol.ts";

/** One pace flag: what the core last reported, and the changes asked for that it has still to report. */
class Asked {
  /** What the core last reported (a phone opens running, in real time). */
  private reported = false;
  /** The changes asked for and not yet reported. */
  private owed = 0;

  /** The flag as the page knows it: what the core reported, with every change asked for since. */
  get now(): boolean {
    return this.reported !== (this.owed % 2 === 1);
  }

  /** The page asks for `value`: a change, unless the flag is that already (the core then has nothing to report). */
  ask(value: boolean): void {
    if (value !== this.now) {
      this.owed += 1;
    }
  }

  /** The core reports `value`: while changes are owed, a change counts as one of them and the page's view stays; with
   *  none owed it is the core's own change and is followed. Returns the flag after it (`now`). */
  report(value: boolean): boolean {
    if (value !== this.reported) {
      this.reported = value;
      if (this.owed > 0) {
        this.owed -= 1;
      }
    }
    return this.now;
  }
}

/** A running phone's pace (module head), one per session; a phone opens running, in real time. */
export class Pace {
  private readonly paused = new Asked();
  private readonly fast = new Asked();

  /** A command on its way to the phone: the pace it asks for is the page's from now. Returns whether it asked for any. */
  ask(c: PhoneCommand): boolean {
    switch (c.cmd) {
      case "pause":
        this.paused.ask(true);
        return true;
      case "resume":
        this.paused.ask(false);
        return true;
      case "full_speed":
        this.fast.ask(c.on);
        return true;
      default:
        return false;
    }
  }

  /** Takes in a status from the core and returns it with the pace as the page knows it. */
  report<S extends Pick<PhoneStatus, "paused" | "fast">>(status: S): S {
    const paused = this.paused.report(status.paused);
    const fast = this.fast.report(status.fast);
    return this.with(status, paused, fast);
  }

  /** A status the page holds, with the pace as the page knows it now (nothing of the core's taken in). */
  over<S extends Pick<PhoneStatus, "paused" | "fast">>(status: S): S {
    return this.with(status, this.paused.now, this.fast.now);
  }

  private with<S extends Pick<PhoneStatus, "paused" | "fast">>(status: S, paused: boolean, fast: boolean): S {
    return paused === status.paused && fast === status.fast ? status : { ...status, paused, fast };
  }
}
