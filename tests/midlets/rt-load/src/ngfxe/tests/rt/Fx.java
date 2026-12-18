// SPDX-License-Identifier: MPL-2.0
package ngfxe.tests.rt;

/** What the scenes share: a sine table in 12-bit fixed point, a small deterministic generator, the textures. */
final class Fx {
    /** One in 12-bit fixed point. */
    static final int ONE = 4096;
    /** Angles: a turn is 1024. */
    static final int TURN = 1024;
    /** sin(2 pi i / 1024) in 12-bit fixed point. */
    static final int[] SIN = new int[TURN];

    static {
        for (int i = 0; i < TURN; i++) {
            SIN[i] = (int) Math.floor(Math.sin(i * 2 * Math.PI / TURN) * ONE + 0.5);
        }
    }

    private Fx() {}

    static int sin(int a) {
        return SIN[a & (TURN - 1)];
    }

    static int cos(int a) {
        return SIN[(a + TURN / 4) & (TURN - 1)];
    }

    /** A linear congruential step: the next of `x`. */
    static int next(int x) {
        return x * 1103515245 + 12345;
    }

    /** The road: grey asphalt with grain, a white dashed line along its middle, kerbs red and white. */
    static int[] road() {
        int[] t = new int[64 * 64];
        int r = 7;
        for (int v = 0; v < 64; v++) {
            for (int u = 0; u < 64; u++) {
                r = next(r);
                int grey = 88 + ((r >>> 24) & 31);
                int c = (grey << 16) | (grey << 8) | grey;
                if (u >= 30 && u < 34 && (v & 31) < 18) {
                    c = 0xF0F0F0;
                } else if (u < 4 || u >= 60) {
                    c = ((v >> 3) & 1) == 0 ? 0xE02020 : 0xF0F0F0;
                }
                t[v * 64 + u] = c;
            }
        }
        return t;
    }

    /** The car's paint: a checker of two reds with a white number band. */
    static int[] paint() {
        int[] t = new int[64 * 64];
        for (int v = 0; v < 64; v++) {
            for (int u = 0; u < 64; u++) {
                int c = (((u >> 3) ^ (v >> 3)) & 1) == 0 ? 0xC01818 : 0x801010;
                if (v >= 24 && v < 40) {
                    c = ((u * 7 + v * 3) & 16) == 0 ? 0xF8F8F8 : 0x2040C0;
                }
                t[v * 64 + u] = c;
            }
        }
        return t;
    }
}
