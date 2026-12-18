// SPDX-License-Identifier: MPL-2.0
package ngfxe.tests.rt;

import javax.microedition.lcdui.Graphics;

/** The scenes of the list, by number (their order in {@link Load#NAMES}). */
final class Play extends Scene {
    static final int THREE_D = 0;
    static final int SPRITES = 1;
    static final int PIXELS = 2;
    static final int GC = 3;
    static final int FLOAT = 4;
    static final int SOUND = 5;
    static final int RMS = 6;
    static final int ALL = 7;

    private World3D world;
    private SpriteField field;
    private Plasma plasma;
    private Churn churn;
    private FloatWork floats;
    private RecordWork records;
    private Music music;
    private long began;
    /** The worker threads of All, and their end. */
    private volatile boolean over;
    private Thread churner;
    private Thread writer;
    private String workerFailure;

    Play(int id, String name, long length) {
        this.id = id;
        this.name = name;
        this.length = length;
    }

    void setup() throws Exception {
        switch (id) {
            case THREE_D:
                world = new World3D();
                world.setup();
                break;
            case SPRITES:
                field = new SpriteField(96, true);
                field.setup();
                break;
            case PIXELS:
                plasma = new Plasma(W, H);
                plasma.setup();
                break;
            case GC:
                churn = new Churn();
                break;
            case FLOAT:
                floats = new FloatWork();
                floats.setup();
                break;
            case SOUND:
                field = new SpriteField(64, true);
                field.setup();
                music = new Music();
                music.start(System.currentTimeMillis());
                break;
            case RMS:
                records = new RecordWork();
                records.setup();
                break;
            default:
                world = new World3D();
                world.setup();
                field = new SpriteField(24, false);
                field.setup();
                plasma = new Plasma(40, 40);
                plasma.setup();
                floats = new FloatWork();
                floats.setup();
                churn = new Churn();
                records = new RecordWork();
                records.setup();
                music = new Music();
                music.start(System.currentTimeMillis());
                workers();
                break;
        }
        began = System.currentTimeMillis();
    }

    /** All's two workers beside the frames: the churn flat out, the record store a step every quarter second. */
    private void workers() {
        churner = new Thread(new Runnable() {
            public void run() {
                int n = 0;
                try {
                    while (!over) {
                        churn.step(n++);
                        Thread.yield();
                    }
                } catch (Throwable t) {
                    workerFailure = "churn " + t;
                }
            }
        });
        writer = new Thread(new Runnable() {
            public void run() {
                int n = 0;
                try {
                    while (!over) {
                        records.step(n++);
                        Thread.sleep(250);
                    }
                } catch (Throwable t) {
                    workerFailure = "rms " + t;
                }
            }
        });
        churner.start();
        writer.start();
    }

    void frame(Graphics g, int n) throws Exception {
        long now = System.currentTimeMillis();
        switch (id) {
            case THREE_D:
                mix(world.draw(g, n));
                break;
            case SPRITES:
                mix(field.draw(g, n, W, H));
                break;
            case PIXELS:
                mix(plasma.draw(g, n, 0, 0));
                break;
            case GC:
                churn.step(n);
                text(g, new String[] {
                    "entries " + churn.size(), "steps " + churn.steps, "free " + Runtime.getRuntime().freeMemory(),
                    "total " + Runtime.getRuntime().totalMemory()
                });
                mix(churn.acc);
                break;
            case FLOAT:
                g.setColor(0x000018);
                g.fillRect(0, 0, W, H);
                floats.step(g, n, 0, 0, W, H);
                g.setColor(0xFFFFFF);
                g.drawString(floats.text, 1, H - 12, Graphics.TOP | Graphics.LEFT);
                mix(floats.acc);
                break;
            case SOUND:
                music.tick(now - began);
                mix(field.draw(g, n, W, H));
                mix(music.switches);
                break;
            case RMS:
                records.step(n);
                text(g, new String[] {
                    "writes " + records.writes, "steps " + records.steps, "available " + records.available()
                });
                mix(records.acc);
                break;
            default:
                music.tick(now - began);
                mix(world.draw(g, n));
                mix(field.draw(g, n, W, H));
                mix(plasma.draw(g, n, W - 42, H - 42));
                floats.step(g, n, 0, 12, 48, 40);
                mix(floats.acc);
                if (workerFailure != null) {
                    throw new RuntimeException(workerFailure);
                }
                break;
        }
    }

    private void text(Graphics g, String[] lines) {
        g.setColor(0x102030);
        g.fillRect(0, 0, W, H);
        g.setColor(0xFFFFFF);
        for (int i = 0; i < lines.length; i++) {
            g.drawString(lines[i], 2, 16 + i * 14, Graphics.TOP | Graphics.LEFT);
        }
        // a bar the length of the free heap
        long free = Runtime.getRuntime().freeMemory();
        long total = Runtime.getRuntime().totalMemory();
        g.setColor(0x40C040);
        g.fillRect(2, H - 14, (int) ((W - 4) * free / (total > 0 ? total : 1)), 10);
    }

    void finish() {
        over = true;
        try {
            if (churner != null) {
                churner.join();
            }
            if (writer != null) {
                writer.join();
            }
        } catch (InterruptedException e) {
            // ended anyway
        }
        if (music != null) {
            music.stop();
        }
        if (records != null) {
            try {
                records.finish();
            } catch (Exception e) {
                // closed anyway
            }
            mix(records.acc);
        }
        if (churn != null && id == ALL) {
            mix(churn.acc);
        }
    }

    String more() {
        StringBuffer b = new StringBuffer();
        if (music != null) {
            b.append("music ").append(music.switches).append(" sw ").append(music.errors).append(" err ");
            if (music.last != null) {
                b.append(music.last).append(' ');
            }
        }
        if (records != null) {
            b.append("rms ").append(records.writes).append(" w ");
        }
        if (churn != null && id == ALL) {
            b.append("gc ").append(churn.steps).append(" st ");
        }
        return b.length() > 0 ? b.toString() : null;
    }
}
