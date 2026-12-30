// SPDX-License-Identifier: MPL-2.0
package com.ngfxe;

import android.app.Activity;
import android.window.SplashScreenView;

/** What Android 12 and later alone have. Called only there, as {@link Since30} is. */
final class Since31 {
  private Since31() {}

  /** Android's start screen goes in one step: the window under it shows the same picture, and a fade would dim it. */
  static void leaveAtOnce(Activity activity) {
    activity.getSplashScreen().setOnExitAnimationListener(SplashScreenView::remove);
  }
}
