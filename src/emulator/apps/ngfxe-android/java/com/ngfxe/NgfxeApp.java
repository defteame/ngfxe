// SPDX-License-Identifier: MPL-2.0
package com.ngfxe;

import android.app.Application;
import android.util.Log;

/** The process: it owns the core, which outlives every page and window. */
public final class NgfxeApp extends Application {
  static final String TAG = "ngfxe";

  /** Why the library did not load; null where it did. */
  static String broken;

  @Override
  public void onCreate() {
    super.onCreate();
    try {
      Core.load(this);
    } catch (LinkageError e) {
      broken = String.valueOf(e.getMessage());
      Log.e(TAG, "the library did not load", e);
    }
  }
}
