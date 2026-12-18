// SPDX-License-Identifier: MPL-2.0
// Compile-time stub from the published MIDP 2.0 specification (JSR-118); `native` stands for "no body".
// Only the members the test MIDlets use.
package javax.microedition.lcdui.game;

import javax.microedition.lcdui.Graphics;

public class LayerManager {
    public LayerManager() {}

    public native void append(Layer l);

    public native void paint(Graphics g, int x, int y);

    public native void setViewWindow(int x, int y, int width, int height);
}
