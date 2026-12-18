// SPDX-License-Identifier: MPL-2.0
package ngfxe.tests.rt;

import javax.microedition.lcdui.Font;
import javax.microedition.lcdui.Graphics;
import javax.microedition.lcdui.game.GameCanvas;

/**
 * A scene: a full-screen canvas whose thread runs the scene's frames flat out (no sleep) for a fixed time of the phone's
 * own clock, then shows its results and stops. Each frame the scene draws into the top {@link #H} rows; the line at the
 * top says what runs and how fast, and the bottom eight rows carry the counts as cells a reader decodes:
 *
 * <pre>
 * rows 120-123: 32 cells of 4x4 pixels, white 1 and black 0, the first bit at the left:
 *               bits 0-3 the mark 1010, bits 4-7 the scene's number, bits 8-31 the frames done
 * rows 124-127: bits 0-19 the guest milliseconds since the scene began, bits 20-27 the scene's checksum,
 *               bit 28 done, bit 29 failed, bits 30-31 the mark 01
 * </pre>
 *
 * The time is the phone's ({@code System.currentTimeMillis}), so the counts are the guest's: the same machine shows the
 * same counts whatever the host's speed.
 */
abstract class Scene extends GameCanvas implements Runnable {
    /** The screen's width. */
    static final int W = 128;
    /** The rows a scene draws: the strip is below them. */
    static final int H = 120;
    /** The strip's first row. */
    static final int STRIP = 120;

    /** The scene's number (its place in the list). */
    int id;
    /** The scene's name. */
    String name;
    /** How long it runs, ms of the phone's clock. */
    long length;
    /** Frames done. */
    int frames;
    /** The scene's checksum, its own sums mixed in. */
    int sum;
    /** It failed: what was thrown. */
    String failure;

    private long t0;
    private final Font small = Font.getFont(Font.FACE_SYSTEM, Font.STYLE_PLAIN, Font.SIZE_SMALL);

    Scene() {
        super(false);
        setFullScreenMode(true);
    }

    /** Made before the clock starts: images, tables, players. */
    abstract void setup() throws Exception;

    /** One frame: its work, and its picture in the top {@link #H} rows. */
    abstract void frame(Graphics g, int n) throws Exception;

    /** After the last frame: players stopped, stores closed. */
    void finish() {}

    /** A line of the results screen beside the counts, or null. */
    String more() {
        return null;
    }

    /** The checksum taken in: a value mixed into {@link #sum}. */
    final void mix(int v) {
        sum = sum * 31 + v;
    }

    public final void run() {
        Graphics g = getGraphics();
        g.setFont(small);
        try {
            setup();
        } catch (Throwable t) {
            failure = "setup: " + t;
        }
        t0 = System.currentTimeMillis();
        long now = t0;
        while (failure == null && now - t0 < length) {
            try {
                frame(g, frames);
            } catch (Throwable t) {
                failure = t.toString();
                break;
            }
            frames++;
            now = System.currentTimeMillis();
            top(g, now - t0);
            strip(g, now - t0, false);
            flushGraphics();
        }
        try {
            finish();
        } catch (Throwable t) {
            if (failure == null) {
                failure = "finish: " + t;
            }
        }
        long el = System.currentTimeMillis() - t0;
        results(g, el);
        strip(g, el, true);
        flushGraphics();
    }

    /** The top line: the scene, its frame rate by the phone's clock, its frames and seconds. */
    private void top(Graphics g, long el) {
        int h = small.getHeight();
        g.setClip(0, 0, W, H);
        g.setColor(0x000000);
        g.fillRect(0, 0, W, h);
        g.setColor(0xFFFF00);
        g.drawString(name + " " + rate(frames, el) + "fps " + frames + "f " + el / 1000 + "s", 1, 0,
                Graphics.TOP | Graphics.LEFT);
        g.setClip(0, 0, W, 128);
    }

    /** The results screen. */
    private void results(Graphics g, long el) {
        int h = small.getHeight();
        g.setClip(0, 0, W, 128);
        g.setColor(0xFFFFFF);
        g.fillRect(0, 0, W, H);
        g.setColor(0x000000);
        g.drawString(name + (failure == null ? " done" : " FAILED"), 1, 0, Graphics.TOP | Graphics.LEFT);
        g.drawString(frames + " frames", 1, h, Graphics.TOP | Graphics.LEFT);
        g.drawString(el + " ms", 1, 2 * h, Graphics.TOP | Graphics.LEFT);
        g.drawString(rate(frames, el) + " fps", 1, 3 * h, Graphics.TOP | Graphics.LEFT);
        g.drawString("sum " + Integer.toHexString(sum & 0xFF), 1, 4 * h, Graphics.TOP | Graphics.LEFT);
        String m = failure != null ? failure : more();
        if (m != null) {
            int y = 5 * h;
            while (m.length() > 0 && y + h <= H) {
                int n = m.length();
                while (n > 1 && small.stringWidth(m.substring(0, n)) > W - 2) {
                    n--;
                }
                g.drawString(m.substring(0, n), 1, y, Graphics.TOP | Graphics.LEFT);
                m = m.substring(n);
                y += h;
            }
        }
    }

    /** Frames a second by the phone's clock, one decimal. */
    static String rate(int frames, long ms) {
        if (ms <= 0) {
            return "0.0";
        }
        long tenths = frames * 10000L / ms;
        return tenths / 10 + "." + tenths % 10;
    }

    /** The counts as cells (the class's comment). */
    final void strip(Graphics g, long el, boolean done) {
        g.setClip(0, 0, W, 128);
        int a = (0xA << 28) | ((id & 0xF) << 24) | (frames & 0xFFFFFF);
        long ms = el > 0xFFFFF ? 0xFFFFF : el;
        int b = ((int) ms << 12) | ((sum & 0xFF) << 4) | (done ? 8 : 0) | (failure != null ? 4 : 0) | 1;
        row(g, STRIP, a);
        row(g, STRIP + 4, b);
    }

    private static void row(Graphics g, int y, int bits) {
        for (int i = 0; i < 32; i++) {
            g.setColor(((bits >>> (31 - i)) & 1) != 0 ? 0xFFFFFF : 0x000000);
            g.fillRect(i * 4, y, 4, 4);
        }
    }
}
