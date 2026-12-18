// SPDX-License-Identifier: MPL-2.0
// Compile-time stub from the published MIDP 2.0 specification (JSR-118); `native` stands for "no body".
// Only the members the test MIDlets use.
package javax.microedition.lcdui;

public class Graphics {
    public static final int LEFT = 4;
    public static final int TOP = 16;

    Graphics() {}

    public native void setColor(int rgb);

    public native void setFont(Font font);

    public native void setClip(int x, int y, int width, int height);

    public native void drawLine(int x1, int y1, int x2, int y2);

    public native void fillRect(int x, int y, int width, int height);

    public native void fillArc(int x, int y, int width, int height, int startAngle, int arcAngle);

    public native void drawString(String str, int x, int y, int anchor);

    public native void drawImage(Image img, int x, int y, int anchor);

    public native void drawRGB(int[] rgbData, int offset, int scanlength, int x, int y, int width, int height,
            boolean processAlpha);
}
