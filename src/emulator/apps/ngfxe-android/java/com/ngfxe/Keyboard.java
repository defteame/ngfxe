// SPDX-License-Identifier: MPL-2.0
package com.ngfxe;

/** What the keyboard takes of a window's foot below Android 11, which tells it and the navigation bar as one. */
final class Keyboard {
  private Keyboard() {}

  /**
   * How much of the glass's foot the keyboard takes, nothing where there is none.
   *
   * @param taken how much it and the navigation bar take together: the bar's height also where the bar is away
   * @param bar the navigation bar's height, there or away
   */
  static int of(int taken, int bar) {
    return taken > bar ? taken : 0;
  }
}
