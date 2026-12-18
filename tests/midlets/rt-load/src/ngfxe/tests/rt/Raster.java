// SPDX-License-Identifier: MPL-2.0
package ngfxe.tests.rt;

/**
 * Triangles into an int[] picture, one scanline at a time: flat, smooth (each vertex its colour) or textured (a 64x64
 * texture, affine, each vertex its shade). A vertex is five ints: x and y in 1/16 pixel, then three values in 16.16
 * (smooth: red, green and blue, 0 to 255; textured: u and v in texels, the shade 0 to 1). The values' gradients are taken
 * once a triangle and stepped along each span.
 */
final class Raster {
    static final int FLAT = 0;
    static final int SMOOTH = 1;
    static final int TEX = 2;

    final int w;
    final int h;
    final int[] buf;
    /** The texture a textured triangle reads: 64x64. */
    int[] tex;
    /** Pixels written, a count for the checksum. */
    int drawn;

    private final int[] gx = new int[3];
    private final int[] gy = new int[3];
    private final int[] at = new int[3];

    Raster(int w, int h) {
        this.w = w;
        this.h = h;
        buf = new int[w * h];
    }

    void tri(int[] t, int o, int mode, int color) {
        int a = o;
        int b = o + 5;
        int c = o + 10;
        if (t[b + 1] < t[a + 1]) {
            int s = a;
            a = b;
            b = s;
        }
        if (t[c + 1] < t[a + 1]) {
            int s = a;
            a = c;
            c = s;
        }
        if (t[c + 1] < t[b + 1]) {
            int s = b;
            b = c;
            c = s;
        }
        int x0 = t[a];
        int y0 = t[a + 1];
        int x1 = t[b];
        int y1 = t[b + 1];
        int x2 = t[c];
        int y2 = t[c + 1];
        if (y2 <= y0) {
            return;
        }
        long det = (long) (x1 - x0) * (y2 - y0) - (long) (x2 - x0) * (y1 - y0);
        if (det == 0) {
            return;
        }
        if (mode != FLAT) {
            for (int k = 0; k < 3; k++) {
                long d1 = t[b + 2 + k] - t[a + 2 + k];
                long d2 = t[c + 2 + k] - t[a + 2 + k];
                gx[k] = (int) ((d1 * (y2 - y0) - d2 * (y1 - y0)) / det);
                gy[k] = (int) ((d2 * (x1 - x0) - d1 * (x2 - x0)) / det);
            }
        }
        int r0 = (y0 + 7) >> 4;
        int r1 = (y2 + 7) >> 4;
        if (r0 < 0) {
            r0 = 0;
        }
        if (r1 > h) {
            r1 = h;
        }
        for (int r = r0; r < r1; r++) {
            int yc = r * 16 + 8;
            int xl = x0 + (int) ((long) (x2 - x0) * (yc - y0) / (y2 - y0));
            int xs;
            if (yc < y1) {
                xs = x0 + (int) ((long) (x1 - x0) * (yc - y0) / (y1 - y0));
            } else {
                xs = x1 + (int) ((long) (x2 - x1) * (yc - y1) / (y2 - y1));
            }
            int left = xl < xs ? xl : xs;
            int right = xl < xs ? xs : xl;
            int c0 = (left + 7) >> 4;
            int c1 = (right + 7) >> 4;
            if (c0 < 0) {
                c0 = 0;
            }
            if (c1 > w) {
                c1 = w;
            }
            if (c0 >= c1) {
                continue;
            }
            int i = r * w + c0;
            int end = r * w + c1;
            drawn += c1 - c0;
            if (mode == FLAT) {
                while (i < end) {
                    buf[i++] = color;
                }
                continue;
            }
            int xc = c0 * 16 + 8;
            for (int k = 0; k < 3; k++) {
                at[k] = (int) (t[a + 2 + k] + (long) gx[k] * (xc - x0) + (long) gy[k] * (yc - y0));
            }
            int p = at[0];
            int q = at[1];
            int s = at[2];
            int dp = gx[0] << 4;
            int dq = gx[1] << 4;
            int ds = gx[2] << 4;
            if (mode == SMOOTH) {
                while (i < end) {
                    buf[i++] = (((p >> 16) & 0xFF) << 16) | (((q >> 16) & 0xFF) << 8) | ((s >> 16) & 0xFF);
                    p += dp;
                    q += dq;
                    s += ds;
                }
            } else {
                int[] x = tex;
                while (i < end) {
                    int texel = x[((q >> 10) & 0xFC0) | ((p >> 16) & 63)];
                    int sh = (s >> 8) & 0x1FF;
                    buf[i++] = ((((texel & 0xFF00FF) * sh) >>> 8) & 0xFF00FF) | ((((texel & 0xFF00) * sh) >>> 8) & 0xFF00);
                    p += dp;
                    q += dq;
                    s += ds;
                }
            }
        }
    }
}
