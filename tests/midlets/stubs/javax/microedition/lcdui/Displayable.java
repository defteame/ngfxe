// SPDX-License-Identifier: MPL-2.0
// Compile-time stub from the published MIDP 2.0 specification (JSR-118); `native` stands for "no body".
// Only the members the test MIDlets use.
package javax.microedition.lcdui;

public abstract class Displayable {
    Displayable() {}

    public native String getTitle();

    public native void setTitle(String s);

    public native boolean isShown();

    public native void addCommand(Command cmd);

    public native void removeCommand(Command cmd);

    public native void setCommandListener(CommandListener l);

    public native int getWidth();

    public native int getHeight();
}
