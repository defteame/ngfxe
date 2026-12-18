// SPDX-License-Identifier: MPL-2.0
// Compile-time stub from the published MIDP 2.0 specification (JSR-118); `native` stands for "no body".
// Only the members the test MIDlets use.
package javax.microedition.lcdui.game;

import javax.microedition.lcdui.Graphics;

public abstract class Layer {
    Layer() {}

    public native void setPosition(int x, int y);

    public final native int getX();

    public final native int getY();

    public abstract void paint(Graphics g);
}
