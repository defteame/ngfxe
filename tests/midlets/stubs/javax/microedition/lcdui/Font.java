// SPDX-License-Identifier: MPL-2.0
// Compile-time stub from the published MIDP 2.0 specification (JSR-118); `native` stands for "no body".
// Only the members the test MIDlets use.
package javax.microedition.lcdui;

public final class Font {
    public static final int STYLE_PLAIN = 0;
    public static final int SIZE_SMALL = 8;
    public static final int FACE_SYSTEM = 0;

    private Font() {}

    public static native Font getFont(int face, int style, int size);

    public native int getHeight();

    public native int stringWidth(String str);
}
