// SPDX-License-Identifier: MPL-2.0
package com.ngfxe;

import android.graphics.Insets;
import android.view.WindowInsets;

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

  /** Nothing of it left for the views inside. */
  static WindowInsets none() {
    return WindowInsets.CONSUMED;
  }
}
