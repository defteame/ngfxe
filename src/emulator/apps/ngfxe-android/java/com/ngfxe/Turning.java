// SPDX-License-Identifier: MPL-2.0
package com.ngfxe;

/** How a camera lies in the device, and which of its sizes serves. Nothing here needs Android. */
final class Turning {
  private Turning() {}

  /**
   * How many quarter turns clockwise set a camera's picture upright for who looks at the display.
   *
   * @param camera how many degrees the camera's pictures are to be turned clockwise with the device as it is meant to be
   *     held (SENSOR_ORIENTATION)
   * @param display how many quarter turns the display's own picture is turned (Display.getRotation)
   * @param front the camera looks at who holds the device, so that it turns the other way
   */
  static int quarters(int camera, int display, boolean front) {
    int of = Math.floorMod(Math.round(camera / 90f), 4);
    return Math.floorMod(front ? of + display : of - display, 4);
  }

  /**
   * The size to take pictures in, by its place among `sizes` (width, height; the camera's way up): the smallest that
   * covers `across` x `down` however the device is held, else the largest there is.
   */
  static int size(int[][] sizes, int across, int down) {
    int need = Math.max(across, down);
    int best = -1;
    for (int i = 0; i < sizes.length; i++) {
      if (best < 0 || better(sizes[i], sizes[best], need)) best = i;
    }
    return best;
  }

  private static boolean better(int[] a, int[] b, int need) {
    boolean serves = Math.min(a[0], a[1]) >= need;
    boolean did = Math.min(b[0], b[1]) >= need;
    if (serves != did) return serves;
    long more = (long) a[0] * a[1] - (long) b[0] * b[1];
    return serves ? more < 0 : more > 0;
  }

  /**
   * One plane of a picture without the gaps its rows and pixels may have, into `to` from `at` on; where it ends there.
   *
   * @param row how many bytes lie between two rows' starts
   * @param pixel how many between two pixels
   */
  static int plane(java.nio.ByteBuffer from, int row, int pixel, int width, int height, byte[] to, int at) {
    byte[] line = new byte[(width - 1) * pixel + 1];
    for (int y = 0; y < height; y++) {
      from.position(y * row);
      if (pixel == 1) {
        from.get(to, at, width);
      } else {
        from.get(line);
        for (int x = 0; x < width; x++) to[at + x] = line[x * pixel];
      }
      at += width;
    }
    return at;
  }
}
