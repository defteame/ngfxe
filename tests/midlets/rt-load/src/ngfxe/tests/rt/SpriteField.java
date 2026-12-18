// SPDX-License-Identifier: MPL-2.0
package ngfxe.tests.rt;

import javax.microedition.lcdui.Graphics;
import javax.microedition.lcdui.Image;
import javax.microedition.lcdui.game.LayerManager;
import javax.microedition.lcdui.game.Sprite;
import javax.microedition.lcdui.game.TiledLayer;

/**
 * Sprites over tiles with MIDP 2.0's game API: a 384x384 world of 8x8 tiles (a background with an animated tile, walls
 * over it), sprites of four 16x16 frames with alpha bouncing about it, turned, collided with the walls (by their boxes)
 * and with each other (every fourth pair by their pixels), the view scrolling over it all; the LayerManager paints it.
 */
final class SpriteField {
    static final int WORLD = 384;

    private final int count;
    private final boolean background;
    private LayerManager lm;
    private TiledLayer back;
    private TiledLayer walls;
    private Sprite[] s;
    private int[] vx;
    private int[] vy;
    private int anim;
    /** Collisions so far. */
    int hits;

    private static final int[] TURNS = {
        Sprite.TRANS_NONE, Sprite.TRANS_ROT90, Sprite.TRANS_ROT180, Sprite.TRANS_ROT270, Sprite.TRANS_MIRROR,
        Sprite.TRANS_MIRROR_ROT90, Sprite.TRANS_MIRROR_ROT180, Sprite.TRANS_MIRROR_ROT270
    };

    /** `count` sprites; with the tiled background or over whatever is drawn first. */
    SpriteField(int count, boolean background) {
        this.count = count;
        this.background = background;
    }

    void setup() {
        Image tiles = Image.createRGBImage(tilePixels(), 64, 8, true);
        lm = new LayerManager();
        s = new Sprite[count];
        vx = new int[count];
        vy = new int[count];
        Image frames = Image.createRGBImage(spritePixels(), 64, 16, true);
        int r = 99;
        for (int i = 0; i < count; i++) {
            s[i] = new Sprite(frames, 16, 16);
            s[i].defineReferencePixel(8, 8);
            r = Fx.next(r);
            int x = 8 + ((r >>> 8) % (WORLD - 32));
            r = Fx.next(r);
            int y = 8 + ((r >>> 8) % (WORLD - 32));
            s[i].setPosition(x, y);
            r = Fx.next(r);
            vx[i] = ((r >>> 12) % 7) - 3;
            r = Fx.next(r);
            vy[i] = ((r >>> 12) % 7) - 3;
            if (vx[i] == 0) {
                vx[i] = 2;
            }
            s[i].setFrame(i & 3);
            lm.append(s[i]);
        }
        walls = new TiledLayer(48, 48, tiles, 8, 8);
        for (int row = 0; row < 48; row++) {
            for (int col = 0; col < 48; col++) {
                if ((col * 13 + row * 7) % 23 == 0 || row == 0 || col == 0 || row == 47 || col == 47) {
                    walls.setCell(col, row, 7);
                }
            }
        }
        lm.append(walls);
        if (background) {
            back = new TiledLayer(48, 48, tiles, 8, 8);
            anim = back.createAnimatedTile(1);
            for (int row = 0; row < 48; row++) {
                for (int col = 0; col < 48; col++) {
                    back.setCell(col, row, (col * 5 + row * 3) % 17 == 0 ? anim : 1 + (col * 7 + row * 3) % 5);
                }
            }
            lm.append(back);
        }
    }

    /** One frame: moved, turned, collided, the view moved and the layers painted into `g` at its top. A value for the
     *  checksum. */
    int draw(Graphics g, int n, int w, int h) {
        for (int i = 0; i < count; i++) {
            Sprite p = s[i];
            int x = p.getX() + vx[i];
            int y = p.getY() + vy[i];
            if (x < 8 || x > WORLD - 24) {
                vx[i] = -vx[i];
                x = p.getX();
            }
            if (y < 8 || y > WORLD - 24) {
                vy[i] = -vy[i];
                y = p.getY();
            }
            p.setPosition(x, y);
            p.nextFrame();
            if ((i & 7) == (n & 7)) {
                p.setTransform(TURNS[(n + i) & 7]);
            }
            if (p.collidesWith(walls, false)) {
                vx[i] = -vx[i];
                vy[i] = -vy[i];
                hits++;
            }
        }
        for (int i = 0; i + 1 < count; i += 2) {
            if (s[i].collidesWith(s[i + 1], (i & 3) == 0)) {
                hits++;
            }
        }
        if (background) {
            back.setAnimatedTile(anim, 1 + (n >> 2) % 5);
        }
        int vxw = (WORLD - w) / 2 + ((Fx.sin(n * 5) * ((WORLD - w) / 2 - 1)) >> 12);
        int vyw = (WORLD - h) / 2 + ((Fx.sin(n * 7 + 100) * ((WORLD - h) / 2 - 1)) >> 12);
        lm.setViewWindow(vxw, vyw, w, h);
        g.setClip(0, 0, w, h);
        lm.paint(g, 0, 0);
        g.setClip(0, 0, Scene.W, 128);
        return hits * 7 + s[n % count].getX() * 3 + s[(n * 7) % count].getY();
    }

    /** Eight 8x8 tiles side by side: none, five grounds, one unused, a wall. */
    private static int[] tilePixels() {
        int[] p = new int[64 * 8];
        int r = 5;
        for (int y = 0; y < 8; y++) {
            for (int x = 0; x < 64; x++) {
                int t = x >> 3;
                r = Fx.next(r);
                int grain = (r >>> 27) & 15;
                int c;
                if (t == 0) {
                    c = 0;
                } else if (t == 7) {
                    c = ((x & 7) == 0 || y == 0) ? 0xFF404040 : 0xFFC08040 + (grain << 8);
                } else {
                    int base = t == 1 ? 0x306030 : t == 2 ? 0x407030 : t == 3 ? 0x305828 : t == 4 ? 0x506838 : 0x386040;
                    c = 0xFF000000 | (base + grain * 0x010101);
                }
                p[y * 64 + x] = c;
            }
        }
        return p;
    }

    /** Four 16x16 frames side by side: a ball with a band, the band turning, transparent around it. */
    private static int[] spritePixels() {
        int[] p = new int[64 * 16];
        for (int y = 0; y < 16; y++) {
            for (int x = 0; x < 64; x++) {
                int f = x >> 4;
                int dx = (x & 15) * 2 - 15;
                int dy = y * 2 - 15;
                int d = dx * dx + dy * dy;
                int c = 0;
                if (d < 220) {
                    int band = ((dx + dy * (f - 1) + 64) >> 2) & 3;
                    c = band == 0 ? 0xFFF0E040 : band == 1 ? 0xFFE04020 : band == 2 ? 0xFF2040E0 : 0xFFF0F0F0;
                    if (d > 160) {
                        c = 0xFF101010;
                    }
                } else if (d < 250) {
                    c = 0x80000000;
                }
                p[y * 64 + x] = c;
            }
        }
        return p;
    }
}
