// SPDX-License-Identifier: MPL-2.0
package com.ngfxe;

import java.io.File;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;

/**
 * One job of copying, of one file or many: how far it is is said a few times a second, and it can be stopped from any
 * thread. What a copy that failed or was stopped left behind is its maker's to take away.
 */
final class Copying {
  private static final int PORTION = 1 << 20;

  /** Room that is left free on the device beside what is copied, bytes. */
  private static final long SPARE = 64L << 20;

  /** What is said where that is not there. */
  static final String NO_ROOM = "There is not enough room on this device.";

  /** How often a job says how far it is. */
  private static final long SAY_NS = 200_000_000L;

  /** Who hears how far a job is. */
  interface Seen {
    /** `done` bytes of `all` are copied; `all` is 0 where nobody knows. */
    void at(long done, long all);
  }

  /** The job was stopped: no fault, and nothing to say, so it has no words. */
  static final class Stopped extends IOException {
    private static final long serialVersionUID = 1;

    Stopped() {
      super("");
    }
  }

  private final long all;
  private final Seen seen;
  private volatile boolean cancelled;
  private long done;
  private long said = System.nanoTime();

  Copying(long all, Seen seen) {
    this.all = all;
    this.seen = seen;
  }

  void cancel() {
    cancelled = true;
  }

  boolean cancelled() {
    return cancelled;
  }

  /** All of `from` to `to`; throws Stopped once the job is stopped. */
  void copy(InputStream from, OutputStream to) throws IOException {
    byte[] portion = new byte[PORTION];
    while (true) {
      if (cancelled) throw new Stopped();
      int n = from.read(portion);
      if (n <= 0) break;
      to.write(portion, 0, n);
      done += n;
      long now = System.nanoTime();
      if (now - said >= SAY_NS) {
        said = now;
        seen.at(done, all);
      }
    }
    to.flush();
  }

  /** Throws, in the person's words, where `bytes` more don't fit on the device `at` is on, which need not be there yet. */
  static void room(File at, long bytes) throws IOException {
    File there = at.getAbsoluteFile();
    while (!there.exists() && there.getParentFile() != null) there = there.getParentFile();
    if (bytes + SPARE > there.getUsableSpace()) {
      throw new IOException(NO_ROOM);
    }
  }
}
