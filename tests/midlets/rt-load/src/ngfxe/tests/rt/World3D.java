// SPDX-License-Identifier: MPL-2.0
package ngfxe.tests.rt;

import javax.microedition.lcdui.Graphics;

/**
 * The 3D world, as the era's racing games drew it on a phone: a fixed-point (12-bit) software renderer into an int[] picture shown
 * with drawRGB. A winding, rolling road ahead of the camera (textured, shaded by distance), grass beside it (flat),
 * pylons (smooth), the car in front (a textured box, lit by its faces) and a cube turning above the road (smooth),
 * sorted far to near and drawn by {@link Raster}. The camera runs along the road a fixed distance a frame.
 */
final class World3D {
    static final int W = Scene.W;
    static final int H = Scene.H;
    /** Road segments drawn ahead. */
    static final int AHEAD = 20;
    /** A segment's length and the road's half width, the grass's, in 12-bit fixed point. */
    static final int SEG = 3 * Fx.ONE;
    static final int HALF = 1600 * Fx.ONE / 1000;
    static final int GRASS = 5 * Fx.ONE;
    /** The camera's height above the road. */
    static final int EYE = 1200 * Fx.ONE / 1000;
    /** Nothing nearer than this is drawn. */
    static final int NEAR = 600 * Fx.ONE / 1000;
    /** The projection: the centre and the focal length in 1/16 pixel. */
    static final int CX = 64 * 16;
    static final int CY = 52 * 16;
    static final int FOCAL = 96 * 16;
    static final int MAX = 220;

    Raster r;
    private int[] road;
    private int[] paint;
    private int[] bg;
    private final int[] tris = new int[MAX * 15];
    private final int[] modes = new int[MAX];
    private final int[] colours = new int[MAX];
    private final int[] depth = new int[MAX];
    private final int[] order = new int[MAX];
    private final int[] texs = new int[MAX];
    private int nt;
    /** Where the camera is along the road, 1/256 of a segment. */
    private int pos;

    // the road's points ahead: left and right edges, the grass's edges, each x, y, z in the camera's space
    private final int[] ex = new int[(AHEAD + 1) * 4];
    private final int[] ey = new int[(AHEAD + 1) * 4];
    private final int[] ez = new int[(AHEAD + 1) * 4];

    void setup() {
        r = new Raster(W, H);
        road = Fx.road();
        paint = Fx.paint();
        bg = new int[W * H];
        for (int y = 0; y < H; y++) {
            int c;
            if (y < CY / 16) {
                int k = y * 255 / (CY / 16);
                c = ((0x30 + (0x70 * k >> 8)) << 16) | ((0x60 + (0x68 * k >> 8)) << 8) | (0xC0 + (0x30 * k >> 8));
            } else {
                c = 0x2A6A2A;
            }
            for (int x = 0; x < W; x++) {
                bg[y * W + x] = c;
            }
        }
    }

    /** The road's bend at a segment, angle units a segment. */
    private static int bend(int seg) {
        return (Fx.sin(seg * 11) * 7 + Fx.sin(seg * 29) * 4) >> 12;
    }

    /** The road's height at a segment. */
    private static int hill(int seg) {
        return Fx.sin(seg * 17) * 3 / 2;
    }

    /** One frame drawn into the raster and shown at the top of `g`: a value for the checksum. */
    int draw(Graphics g, int n) {
        System.arraycopy(bg, 0, r.buf, 0, W * H);
        nt = 0;
        track();
        int yaw = (Fx.sin(n * 13) * 60) >> 12;
        box(0, -EYE + 350 * Fx.ONE / 1000, 3300 * Fx.ONE / 1000, 700 * Fx.ONE / 1000, 350 * Fx.ONE / 1000,
                1100 * Fx.ONE / 1000, yaw, 0, true);
        box(1500 * Fx.ONE / 1000, Fx.ONE, 7 * Fx.ONE, 600 * Fx.ONE / 1000, 600 * Fx.ONE / 1000, 600 * Fx.ONE / 1000,
                n * 9, n * 5, false);
        sort();
        r.drawn = 0;
        for (int k = 0; k < nt; k++) {
            int i = order[k];
            r.tex = texs[i] == 0 ? road : paint;
            r.tri(tris, i * 15, modes[i], colours[i]);
        }
        g.drawRGB(r.buf, 0, W, 0, 0, W, H, false);
        pos += 70;
        return r.drawn * 31 + r.buf[(n * 997) % (W * H)];
    }

    /** The road ahead: its points in the camera's space, then each segment's quads, far ones first. */
    private void track() {
        int seg = pos >> 8;
        int frac = pos & 255;
        int heading = 0;
        int x = 0;
        int z = -(SEG * frac >> 8);
        int y0 = hill(seg);
        for (int j = 0; j <= AHEAD; j++) {
            int y = hill(seg + j) - y0 - EYE;
            int s = Fx.sin(heading);
            int c = Fx.cos(heading);
            // across the road: (cos, -sin) in x and z
            int k = j * 4;
            ex[k] = x - (c * HALF >> 12);
            ez[k] = z + (s * HALF >> 12);
            ex[k + 1] = x + (c * HALF >> 12);
            ez[k + 1] = z - (s * HALF >> 12);
            ex[k + 2] = x - (c * GRASS >> 12);
            ez[k + 2] = z + (s * GRASS >> 12);
            ex[k + 3] = x + (c * GRASS >> 12);
            ez[k + 3] = z - (s * GRASS >> 12);
            ey[k] = y;
            ey[k + 1] = y;
            ey[k + 2] = y;
            ey[k + 3] = y;
            heading += bend(seg + j);
            x += Fx.sin(heading) * SEG >> 12;
            z += Fx.cos(heading) * SEG >> 12;
        }
        for (int j = AHEAD; j >= 1; j--) {
            int a = (j - 1) * 4;
            int b = j * 4;
            // the road's shade in 16.16: 1 near, 0.375 at the farthest
            int shade = 65536 - j * (40960 / AHEAD);
            int grass = ((seg + j) & 1) == 0 ? 0x2E8A2E : 0x247424;
            // the grass beside, left then right
            quad(a + 2, a, b, b + 2, Raster.FLAT, grass, 0, 0, 0);
            quad(a + 1, a + 3, b + 3, b + 1, Raster.FLAT, grass, 0, 0, 0);
            // the road: u across, v along (a segment is half the texture)
            int v0 = ((seg + j - 1) & 1) * 32 << 16;
            quad(a, a + 1, b + 1, b, Raster.TEX, 0, shade, v0, v0 + (32 << 16));
            if (((seg + j) % 3) == 0) {
                pylon(b, -1);
                pylon(b + 1, 1);
            }
        }
    }

    /** A quad of the road's points p0..p3 as two triangles; textured (the road's texture): u across 0..63, v from v0
     *  to v1, the shade in 16.16. */
    private void quad(int p0, int p1, int p2, int p3, int mode, int colour, int shade, int v0, int v1) {
        int d = (ez[p0] + ez[p1] + ez[p2] + ez[p3]) >> 2;
        add3(p0, p1, p2, mode, colour, d, 0, 63 << 16, 63 << 16, v0, v0, v1, shade);
        add3(p0, p2, p3, mode, colour, d, 0, 63 << 16, 0, v0, v1, v1, shade);
    }

    private void add3(int p0, int p1, int p2, int mode, int colour, int d, int u0, int u1, int u2, int w0, int w1,
            int w2, int shade) {
        if (nt >= MAX || ez[p0] < NEAR || ez[p1] < NEAR || ez[p2] < NEAR) {
            return;
        }
        int o = nt * 15;
        put(o, ex[p0], ey[p0], ez[p0], u0, w0, shade);
        put(o + 5, ex[p1], ey[p1], ez[p1], u1, w1, shade);
        put(o + 10, ex[p2], ey[p2], ez[p2], u2, w2, shade);
        modes[nt] = mode;
        colours[nt] = colour;
        texs[nt] = 0;
        depth[nt] = d;
        nt++;
    }

    /** A vertex projected: x and y in 1/16 pixel, its values beside. */
    private void put(int o, int x, int y, int z, int a, int b, int c) {
        tris[o] = CX + (int) ((long) x * FOCAL / z);
        tris[o + 1] = CY - (int) ((long) y * FOCAL / z);
        tris[o + 2] = a;
        tris[o + 3] = b;
        tris[o + 4] = c;
    }

    /** A pylon at a road edge point: two smooth triangles standing up, orange to white. */
    private void pylon(int p, int side) {
        if (nt + 2 > MAX || ez[p] < NEAR) {
            return;
        }
        int x = ex[p] + side * (300 * Fx.ONE / 1000);
        int y = ey[p];
        int z = ez[p];
        int hgt = 900 * Fx.ONE / 1000;
        int half = 220 * Fx.ONE / 1000;
        int o = nt * 15;
        put(o, x - half, y, z, 255 << 16, 110 << 16, 0);
        put(o + 5, x + half, y, z, 255 << 16, 110 << 16, 0);
        put(o + 10, x, y + hgt, z, 255 << 16, 250 << 16, 240 << 16);
        modes[nt] = Raster.SMOOTH;
        depth[nt] = z;
        texs[nt] = 0;
        nt++;
        o = nt * 15;
        put(o, x - half, y, z + 50, 200 << 16, 60 << 16, 0);
        put(o + 5, x + half / 2, y, z + 300, 200 << 16, 60 << 16, 0);
        put(o + 10, x, y + hgt, z, 255 << 16, 250 << 16, 240 << 16);
        modes[nt] = Raster.SMOOTH;
        depth[nt] = z + 100;
        texs[nt] = 0;
        nt++;
    }

    // a cube's corners and faces: each face its four corners and its normal's axis and sign
    private static final int[] CORNER = {
        -1, -1, -1, 1, -1, -1, 1, 1, -1, -1, 1, -1, -1, -1, 1, 1, -1, 1, 1, 1, 1, -1, 1, 1
    };
    private static final int[] FACE = {
        0, 1, 2, 3, 2, -1, 5, 4, 7, 6, 2, 1, 4, 0, 3, 7, 0, -1, 1, 5, 6, 2, 0, 1, 3, 2, 6, 7, 1, 1, 4, 5, 1, 0, 1, -1
    };
    private final int[] cx = new int[8];
    private final int[] cy = new int[8];
    private final int[] cz = new int[8];

    /** A box at (x, y, z) with half sizes (hx, hy, hz), turned by yaw then pitch: textured and lit, or smooth. */
    private void box(int x, int y, int z, int hx, int hy, int hz, int yaw, int pitch, boolean textured) {
        int sy = Fx.sin(yaw);
        int cyw = Fx.cos(yaw);
        int sp = Fx.sin(pitch);
        int cp = Fx.cos(pitch);
        for (int i = 0; i < 8; i++) {
            int lx = CORNER[i * 3] * hx;
            int ly = CORNER[i * 3 + 1] * hy;
            int lz = CORNER[i * 3 + 2] * hz;
            // pitch about x, then yaw about y
            int y1 = (ly * cp - lz * sp) >> 12;
            int z1 = (ly * sp + lz * cp) >> 12;
            int x2 = (lx * cyw + z1 * sy) >> 12;
            int z2 = (z1 * cyw - lx * sy) >> 12;
            cx[i] = x + x2;
            cy[i] = y + y1;
            cz[i] = z + z2;
        }
        for (int f = 0; f < 6; f++) {
            int k = f * 6;
            // the face's normal turned as the box is
            int axis = FACE[k + 4];
            int sign = FACE[k + 5];
            int nx = axis == 0 ? sign * Fx.ONE : 0;
            int ny = axis == 1 ? sign * Fx.ONE : 0;
            int nz = axis == 2 ? sign * Fx.ONE : 0;
            int ny1 = (ny * cp - nz * sp) >> 12;
            int nz1 = (ny * sp + nz * cp) >> 12;
            int nx2 = (nx * cyw + nz1 * sy) >> 12;
            int nz2 = (nz1 * cyw - nx * sy) >> 12;
            int a = FACE[k];
            int b = FACE[k + 1];
            int c = FACE[k + 2];
            int d = FACE[k + 3];
            int mx = (cx[a] + cx[c]) >> 1;
            int my = (cy[a] + cy[c]) >> 1;
            int mz = (cz[a] + cz[c]) >> 1;
            // seen from the camera only when it faces it
            if ((long) nx2 * mx + (long) ny1 * my + (long) nz2 * mz >= 0) {
                continue;
            }
            // lit from above, left and in front
            int lit = (-nx2 * 1600 + ny1 * 3300 - nz2 * 1800) >> 12;
            int shade = 1400 + (lit > 0 ? lit * 2700 / 4096 : 0);
            if (textured) {
                corner3(a, b, c, Raster.TEX, 1, 0, 63, 63, 0, 0, 63, shade << 4, mz);
                corner3(a, c, d, Raster.TEX, 1, 0, 63, 0, 0, 63, 63, shade << 4, mz);
            } else {
                corner3(a, b, c, Raster.SMOOTH, 0, 0, 0, 0, 0, 0, 0, shade, mz);
                corner3(a, c, d, Raster.SMOOTH, 0, 0, 0, 0, 0, 0, 0, shade, mz);
            }
        }
    }

    /** A triangle of the box's corners: textured with (u, v) per corner, or smooth with each corner's own colour. */
    private void corner3(int a, int b, int c, int mode, int tex, int ua, int ub, int uc, int va, int vb, int vc,
            int shade, int d) {
        if (nt >= MAX || cz[a] < NEAR || cz[b] < NEAR || cz[c] < NEAR) {
            return;
        }
        int o = nt * 15;
        if (mode == Raster.TEX) {
            put(o, cx[a], cy[a], cz[a], ua << 16, va << 16, shade);
            put(o + 5, cx[b], cy[b], cz[b], ub << 16, vb << 16, shade);
            put(o + 10, cx[c], cy[c], cz[c], uc << 16, vc << 16, shade);
        } else {
            smooth(o, a, shade);
            smooth(o + 5, b, shade);
            smooth(o + 10, c, shade);
        }
        modes[nt] = mode;
        texs[nt] = tex;
        depth[nt] = d;
        nt++;
    }

    /** A corner of the smooth cube: its colour by its place, lit. */
    private void smooth(int o, int i, int shade) {
        int red = CORNER[i * 3] > 0 ? 240 : 60;
        int green = CORNER[i * 3 + 1] > 0 ? 220 : 40;
        int blue = CORNER[i * 3 + 2] > 0 ? 250 : 90;
        put(o, cx[i], cy[i], cz[i], red * shade << 4, green * shade << 4, blue * shade << 4);
    }

    /** The triangles far to near (insertion sort by depth). */
    private void sort() {
        for (int i = 0; i < nt; i++) {
            int v = order[i] = i;
            int d = depth[v];
            int j = i;
            while (j > 0 && depth[order[j - 1]] < d) {
                order[j] = order[j - 1];
                j--;
            }
            order[j] = v;
        }
    }
}
