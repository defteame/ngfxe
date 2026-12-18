// SPDX-License-Identifier: MPL-2.0
// Compile-time stub from the published MIDP 2.0 specification (JSR-118); `native` stands for "no body".
// Only the members the test MIDlets use.
package javax.microedition.lcdui.game;

import javax.microedition.lcdui.Graphics;
import javax.microedition.lcdui.Image;

public class Sprite extends Layer {
    public static final int TRANS_NONE = 0;
    public static final int TRANS_ROT90 = 5;
    public static final int TRANS_ROT180 = 3;
    public static final int TRANS_ROT270 = 6;
    public static final int TRANS_MIRROR = 2;
    public static final int TRANS_MIRROR_ROT90 = 7;
    public static final int TRANS_MIRROR_ROT180 = 1;
    public static final int TRANS_MIRROR_ROT270 = 4;

    public Sprite(Image image, int frameWidth, int frameHeight) {}

    public native void defineReferencePixel(int x, int y);

    public native void setFrame(int sequenceIndex);

    public native void nextFrame();

    public final native void paint(Graphics g);

    public native void setTransform(int transform);

    public final native boolean collidesWith(Sprite s, boolean pixelLevel);

    public final native boolean collidesWith(TiledLayer t, boolean pixelLevel);
}
