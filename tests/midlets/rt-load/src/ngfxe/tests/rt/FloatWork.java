// SPDX-License-Identifier: MPL-2.0
package ngfxe.tests.rt;

import javax.microedition.lcdui.Graphics;

/**
 * CLDC 1.1's floating point: a torus of 120 points turned by a double-precision matrix made from sines and cosines of
 * the frame's angles, each point's distance by a square root, projected in single precision and drawn as a wireframe
 * coloured by depth; a float and a double turned to text and parsed back each frame.
 */
final class FloatWork {
    private static final int U = 12;
    private static final int V = 10;
    private final double[] px = new double[U * V];
    private final double[] py = new double[U * V];
    private final double[] pz = new double[U * V];
    private final float[] sx = new float[U * V];
    private final float[] sy = new float[U * V];
    private final int[] shade = new int[U * V];
    /** What the steps computed, for the checksum. */
    int acc;
    /** The last texts made. */
    String text = "";

    void setup() {
        for (int i = 0; i < U; i++) {
            double u = i * 2 * Math.PI / U;
            for (int j = 0; j < V; j++) {
                double v = j * 2 * Math.PI / V;
                int k = i * V + j;
                px[k] = (2.0 + 0.8 * Math.cos(v)) * Math.cos(u);
                py[k] = 0.8 * Math.sin(v);
                pz[k] = (2.0 + 0.8 * Math.cos(v)) * Math.sin(u);
            }
        }
    }

    /** One frame's maths, drawn into the box (x0, y0, w, h) of `g` when `g` is given. */
    void step(Graphics g, int n, int x0, int y0, int w, int h) {
        double a = n * 0.05;
        double b = n * 0.031;
        double ca = Math.cos(a);
        double sa = Math.sin(a);
        double cb = Math.cos(b);
        double sb = Math.sin(b);
        // the rotation about y by a, then about x by b
        double m00 = ca;
        double m01 = 0;
        double m02 = sa;
        double m10 = sa * sb;
        double m11 = cb;
        double m12 = -ca * sb;
        double m20 = -sa * cb;
        double m21 = sb;
        double m22 = ca * cb;
        float f = (float) (h * 1.1);
        float cxf = x0 + w / 2f;
        float cyf = y0 + h / 2f;
        double sum = 0;
        for (int k = 0; k < U * V; k++) {
            double x = m00 * px[k] + m01 * py[k] + m02 * pz[k];
            double y = m10 * px[k] + m11 * py[k] + m12 * pz[k];
            double z = m20 * px[k] + m21 * py[k] + m22 * pz[k] + 7.0;
            double d = Math.sqrt(x * x + y * y + z * z);
            float q = f / (float) z;
            sx[k] = cxf + (float) x * q;
            sy[k] = cyf - (float) y * q;
            int s = (int) (255 - (d - 4.0) * 60);
            shade[k] = s < 40 ? 40 : s > 255 ? 255 : s;
            sum += d;
        }
        String fs = Float.toString(sx[n % (U * V)]);
        float fb = Float.parseFloat(fs);
        String ds = Double.toString(sum / (U * V));
        double db = Double.parseDouble(ds);
        acc = acc * 31 + Float.floatToIntBits(fb) + (int) Double.doubleToLongBits(db);
        text = fs + " " + ds;
        if (g == null) {
            return;
        }
        g.setClip(x0, y0, w, h);
        for (int i = 0; i < U; i++) {
            for (int j = 0; j < V; j++) {
                int k = i * V + j;
                int r = ((i + 1) % U) * V + j;
                int d = i * V + (j + 1) % V;
                int c = shade[k];
                g.setColor((c << 16) | ((c * 3 / 4) << 8) | (255 - c / 2));
                g.drawLine((int) sx[k], (int) sy[k], (int) sx[r], (int) sy[r]);
                g.drawLine((int) sx[k], (int) sy[k], (int) sx[d], (int) sy[d]);
            }
        }
        g.setClip(0, 0, Scene.W, 128);
    }
}
