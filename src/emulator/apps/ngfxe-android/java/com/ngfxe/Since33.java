// SPDX-License-Identifier: MPL-2.0
package com.ngfxe;

import android.app.Activity;
import android.window.OnBackInvokedCallback;
import android.window.OnBackInvokedDispatcher;

/** What Android 13 and later alone have. Called only there, as {@link Since30} is. */
final class Since33 {
  private Since33() {}

  /** The one that has Back now; null: Android itself. */
  private static OnBackInvokedCallback taken;

  /** Gives Back to `to`, or, with null, back to Android. */
  static void back(Activity window, Runnable to) {
    OnBackInvokedDispatcher from = window.getOnBackInvokedDispatcher();
    if (taken != null) from.unregisterOnBackInvokedCallback(taken);
    taken = to == null ? null : to::run;
    if (taken != null) from.registerOnBackInvokedCallback(OnBackInvokedDispatcher.PRIORITY_DEFAULT, taken);
  }
}
