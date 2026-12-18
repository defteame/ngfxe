// SPDX-License-Identifier: MPL-2.0
// Compile-time stub from the published MIDP 2.0 specification (JSR-118); `native` stands for "no body".
// Only the members the test MIDlets use.
package javax.microedition.lcdui;

import java.io.IOException;
import java.io.InputStream;

public class Image {
    Image() {}

    public static native Image createImage(int width, int height);

    public static native Image createRGBImage(int[] rgb, int width, int height, boolean processAlpha);

    public native Graphics getGraphics();

    public native int getWidth();

    public native int getHeight();

    public native void getRGB(int[] rgbData, int offset, int scanlength, int x, int y, int width, int height);
}
