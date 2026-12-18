// SPDX-License-Identifier: MPL-2.0
// Compile-time stub from the published MIDP 2.0 specification (JSR-118); `native` stands for "no body".
// Only the members the test MIDlets use.
package javax.microedition.lcdui;

import javax.microedition.midlet.MIDlet;

public class Display {
    Display() {}

    public static native Display getDisplay(MIDlet m);

    public native Displayable getCurrent();

    public native void setCurrent(Displayable nextDisplayable);

    public native void callSerially(Runnable r);

    public native boolean isColor();

    public native int numColors();

    public native int numAlphaLevels();
}
