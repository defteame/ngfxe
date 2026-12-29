// SPDX-License-Identifier: MPL-2.0
package com.ngfxe;

import android.graphics.Insets;
import android.view.Window;
import android.view.WindowInsets;
import android.view.WindowInsetsController;
import android.view.WindowManager;

/**
 * What Android 11 and later alone have. Called only there (`Build.VERSION.SDK_INT`): `cargo xtask android build`
 * compiles every other class against the oldest Android too.
 */
final class Since30 {
  private Since30() {}

  /** What the bars, the camera's hole and the keyboard take of the window. */
  static Insets taken(WindowInsets insets) {
    return insets.getInsets(
        WindowInsets.Type.systemBars() | WindowInsets.Type.displayCutout() | WindowInsets.Type.ime());
  }

  /** How much of the window's foot the keyboard takes. */
  static int keyboard(WindowInsets insets) {
    return insets.getInsets(WindowInsets.Type.ime()).bottom;
  }

  /** The bars away or there, and the window under them and under the camera's hole in every way it is held. */
  static void lay(Window window, boolean away) {
    WindowManager.LayoutParams of = window.getAttributes();
    if (of.layoutInDisplayCutoutMode != WindowManager.LayoutParams.LAYOUT_IN_DISPLAY_CUTOUT_MODE_ALWAYS) {
      of.layoutInDisplayCutoutMode = WindowManager.LayoutParams.LAYOUT_IN_DISPLAY_CUTOUT_MODE_ALWAYS;
      window.setAttributes(of);
    }
    window.setDecorFitsSystemWindows(false);
    WindowInsetsController bars = window.getInsetsController();
    if (bars == null) return;
    bars.setSystemBarsBehavior(WindowInsetsController.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE);
    if (away) bars.hide(WindowInsets.Type.systemBars());
    else bars.show(WindowInsets.Type.systemBars());
  }
}
