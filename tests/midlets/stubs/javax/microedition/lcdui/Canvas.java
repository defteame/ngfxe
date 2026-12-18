// SPDX-License-Identifier: MPL-2.0
// Compile-time stub from the published MIDP 2.0 specification (JSR-118); `native` stands for "no body".
// Only the members the test MIDlets use.
package javax.microedition.lcdui;

public abstract class Canvas extends Displayable {
    protected Canvas() {}

    protected abstract void paint(Graphics g);

    public final native void repaint();

    public native boolean isDoubleBuffered();

    public native void setFullScreenMode(boolean mode);
}
