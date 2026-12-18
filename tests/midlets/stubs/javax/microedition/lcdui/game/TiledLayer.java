// SPDX-License-Identifier: MPL-2.0
// Compile-time stub from the published MIDP 2.0 specification (JSR-118); `native` stands for "no body".
// Only the members the test MIDlets use.
package javax.microedition.lcdui.game;

import javax.microedition.lcdui.Graphics;
import javax.microedition.lcdui.Image;

public class TiledLayer extends Layer {
    public TiledLayer(int columns, int rows, Image image, int tileWidth, int tileHeight) {}

    public native int createAnimatedTile(int staticTileIndex);

    public native void setAnimatedTile(int animatedTileIndex, int staticTileIndex);

    public native void setCell(int col, int row, int tileIndex);

    public final native void paint(Graphics g);
}
