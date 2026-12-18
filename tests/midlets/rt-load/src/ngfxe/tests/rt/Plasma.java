// SPDX-License-Identifier: MPL-2.0
package ngfxe.tests.rt;

import javax.microedition.lcdui.Graphics;
import javax.microedition.lcdui.Image;

/**
 * Per-pixel effects every frame, with MIDP 2.0's pixel calls: a plasma computed for every pixel, drawn with drawRGB into
 * a mutable image with shapes over it, read back whole with getRGB, rippled pixel by pixel into the picture shown with
 * drawRGB; then a 32x32 picture drawn with shapes, read back, given an alpha channel by its brightness, made an image
 * with createRGBImage and drawn over the picture four times, blended.
 */
final class Plasma {
    private final int w;
    private final int h;
    private int[] plasma;
    private int[] back;
    private int[] out;
    private int[] pal;
    private int[] small;
    private Image off;
    private Graphics og;
    private Image spot;
    private Graphics sg;

    Plasma(int w, int h) {
        this.w = w;
        this.h = h;
    }

    void setup() {
        plasma = new int[w * h];
        back = new int[w * h];
        out = new int[w * h];
        small = new int[32 * 32];
        pal = new int[256];
        for (int i = 0; i < 256; i++) {
            int r = 128 + (Fx.sin(i * 4) >> 5);
            int g = 128 + (Fx.sin(i * 4 + 340) >> 5);
            int b = 128 + (Fx.sin(i * 4 + 680) >> 5);
            pal[i] = (clamp(r) << 16) | (clamp(g) << 8) | clamp(b);
        }
        off = Image.createImage(w, h);
        og = off.getGraphics();
        spot = Image.createImage(32, 32);
        sg = spot.getGraphics();
    }

    private static int clamp(int v) {
        return v < 0 ? 0 : v > 255 ? 255 : v;
    }

    /** One frame drawn at (x, y) of `g`: a value for the checksum. */
    int draw(Graphics g, int n, int x0, int y0) {
        // the plasma: three waves and their sum's palette, every pixel
        int t1 = n * 6;
        int t2 = n * 4;
        int t3 = n * 3;
        int i = 0;
        for (int y = 0; y < h; y++) {
            int wy = Fx.sin(y * 9 + t2) + Fx.sin((y * 5 + t3) * 2);
            for (int x = 0; x < w; x++) {
                int v = Fx.sin(x * 8 + t1) + wy + Fx.sin((x + y) * 6 - t1);
                plasma[i++] = pal[((v >> 6) + n) & 255];
            }
        }
        // into the mutable image, shapes over it, then read back whole
        og.drawRGB(plasma, 0, w, 0, 0, w, h, false);
        for (int k = 0; k < 4; k++) {
            og.setColor(k == 0 ? 0xFFFFFF : k == 1 ? 0x000000 : k == 2 ? 0xFF2020 : 0x2020FF);
            int cx = w / 2 + ((Fx.sin(n * 7 + k * 256) * (w / 3)) >> 12);
            int cy = h / 2 + ((Fx.cos(n * 5 + k * 256) * (h / 3)) >> 12);
            og.fillArc(cx - 10, cy - 10, 20, 20, 0, 360);
            og.drawLine(0, cy, w - 1, cx % h);
        }
        off.getRGB(back, 0, w, 0, 0, w, h);
        // a ripple: each pixel taken from a place moved by two waves
        i = 0;
        for (int y = 0; y < h; y++) {
            int dx = Fx.sin(y * 24 + n * 20) >> 10;
            for (int x = 0; x < w; x++) {
                int dy = Fx.sin(x * 24 + n * 16) >> 10;
                int sx = x + dx;
                int sy = y + dy;
                if (sx < 0) {
                    sx = 0;
                } else if (sx >= w) {
                    sx = w - 1;
                }
                if (sy < 0) {
                    sy = 0;
                } else if (sy >= h) {
                    sy = h - 1;
                }
                out[i++] = back[sy * w + sx];
            }
        }
        g.drawRGB(out, 0, w, x0, y0, w, h, false);
        // a spot with alpha by brightness, made each frame and blended four times
        sg.setColor(0x000000);
        sg.fillRect(0, 0, 32, 32);
        sg.setColor(pal[(n * 3) & 255]);
        sg.fillArc(2, 2, 28, 28, 0, 360);
        sg.setColor(0xFFFFFF);
        sg.fillArc(8 + (n & 7), 8, 10, 10, 0, 360);
        spot.getRGB(small, 0, 32, 0, 0, 32, 32);
        for (int k = 0; k < 1024; k++) {
            int c = small[k] & 0xFFFFFF;
            int a = ((c >> 16) + ((c >> 8) & 255) + (c & 255)) / 3;
            small[k] = (a << 24) | c;
        }
        Image im = Image.createRGBImage(small, 32, 32, true);
        g.setClip(x0, y0, w, h);
        for (int k = 0; k < 4; k++) {
            int px = x0 + w / 2 - 16 + ((Fx.cos(n * 9 + k * 256) * (w / 2 - 16)) >> 12);
            int py = y0 + h / 2 - 16 + ((Fx.sin(n * 11 + k * 256) * (h / 2 - 16)) >> 12);
            g.drawImage(im, px, py, Graphics.TOP | Graphics.LEFT);
        }
        g.setClip(0, 0, Scene.W, 128);
        return out[(n * 131) % (w * h)] ^ small[(n * 17) & 1023];
    }
}
