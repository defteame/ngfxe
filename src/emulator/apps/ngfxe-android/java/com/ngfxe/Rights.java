// SPDX-License-Identifier: MPL-2.0
package com.ngfxe;

import android.app.Activity;
import android.content.Context;
import android.content.pm.PackageManager;
import android.os.Handler;
import android.os.Looper;
import java.util.ArrayDeque;
import java.util.function.Consumer;

/**
 * The rights Android asks the person for. Each is asked for when it is first needed and never before, one question at a
 * time; a no leaves everything else as it is.
 */
final class Rights {
  /** The request code of ours; no picker has it (`Documents`). */
  private static final int CODE = 0x2000;

  private static final Handler MAIN = new Handler(Looper.getMainLooper());

  private static final class Question {
    final String right;
    final Consumer<Boolean> said;

    Question(String right, Consumer<Boolean> said) {
      this.right = right;
      this.said = said;
    }
  }

  /** The questions in order, the one being asked first; the main thread's, as all below. */
  private static final ArrayDeque<Question> waiting = new ArrayDeque<>();

  private static boolean asking;
  private static Activity window;

  private Rights() {}

  /** Whether the person has given the app a right (a constant of Manifest.permission). */
  static boolean given(Context c, String right) {
    return c.checkSelfPermission(right) == PackageManager.PERMISSION_GRANTED;
  }

  /** Has Android ask the person for a right. `said` comes on the main thread: at once where it is given already, and a
   * no where the app has no window. Android itself says no without a question once the person has refused it twice. */
  static void ask(String right, Consumer<Boolean> said) {
    MAIN.post(
        () -> {
          waiting.add(new Question(right, said));
          next();
        });
  }

  private static void next() {
    while (!asking && !waiting.isEmpty()) {
      String right = waiting.peek().right;
      if (window != null && !given(window, right)) {
        asking = true;
        window.requestPermissions(new String[] {right}, CODE);
      } else {
        Question q = waiting.remove();
        q.said.accept(window != null);
      }
    }
  }

  /** The app's window is there. */
  static void in(Activity w) {
    window = w;
  }

  /** The window's answer from Android; false for another's. What counts is what the app may do now: an answer without
   * content comes where Android gave the question up. */
  static boolean answered(int code) {
    if (code != CODE) return false;
    asking = false;
    if (!waiting.isEmpty()) {
      Question q = waiting.remove();
      q.said.accept(window != null && given(window, q.right));
    }
    next();
    return true;
  }

  /** A window is gone for good, and with it the question over it. */
  static void gone(Activity w) {
    if (window != w) return;
    window = null;
    asking = false;
    next();
  }
}
