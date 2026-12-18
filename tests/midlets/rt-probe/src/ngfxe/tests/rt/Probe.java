// SPDX-License-Identifier: MPL-2.0
package ngfxe.tests.rt;

import java.io.ByteArrayInputStream;
import java.util.Vector;
import javax.microedition.lcdui.Canvas;
import javax.microedition.lcdui.Display;
import javax.microedition.lcdui.Font;
import javax.microedition.lcdui.Graphics;
import javax.microedition.media.Manager;
import javax.microedition.media.Player;
import javax.microedition.media.control.ToneControl;
import javax.microedition.midlet.MIDlet;

/**
 * The platform probe: what the phone's Java offers, a page of lines every two seconds on a full-screen canvas, the
 * pages over and over. Its properties (the configuration and profile, the optional APIs' versions, what MMAPI says it
 * supports), which optional classes load, the media types and protocols MMAPI plays, the display and the heap; then a
 * player of each kind made from bytes made here (a MIDI file, a tone sequence, a WAV, an AMR, an MP3) and the capture
 * locators, each line saying how far it got or what refused it.
 */
public final class Probe extends MIDlet implements Runnable {
    /** A page's time on the screen, ms. */
    private static final int PAGE_MS = 2000;

    /** The properties shown: CLDC's and MIDP's, the optional APIs', MMAPI's. */
    private static final String[] PROPERTIES = {
        "microedition.platform",
        "microedition.configuration",
        "microedition.profiles",
        "microedition.locale",
        "microedition.encoding",
        "microedition.m3g.version",
        "microedition.media.version",
        "microedition.amms.version",
        "microedition.io.file.FileConnection.version",
        "microedition.pim.version",
        "microedition.global.version",
        "microedition.location.version",
        "microedition.jtwi.version",
        "microedition.commports",
        "bluetooth.api.version",
        "wireless.messaging.sms.smsc",
        "wireless.messaging.mms.mmsc",
        "supports.mixing",
        "supports.audio.capture",
        "supports.video.capture",
        "supports.recording",
        "audio.encodings",
        "video.encodings",
        "video.snapshot.encodings",
        "streamable.contents",
    };

    /** The classes looked for. */
    private static final String[] CLASSES = {
        "javax.microedition.m3g.Graphics3D",
        "javax.microedition.m3g.Loader",
        "javax.microedition.media.Manager",
        "javax.microedition.media.control.ToneControl",
        "javax.microedition.media.control.VideoControl",
        "javax.microedition.media.control.RecordControl",
        "javax.microedition.media.control.VolumeControl",
        "javax.microedition.media.control.MIDIControl",
        "javax.microedition.lcdui.game.GameCanvas",
        "javax.microedition.lcdui.game.TiledLayer",
        "com.nokia.mid.ui.DirectUtils",
        "com.nokia.mid.ui.FullCanvas",
        "com.nokia.mid.sound.Sound",
        "javax.microedition.io.file.FileConnection",
        "javax.microedition.pim.PIM",
        "javax.bluetooth.LocalDevice",
        "javax.wireless.messaging.MessageConnection",
        "javax.wireless.messaging.MultipartMessage",
        "javax.microedition.global.Formatter",
        "javax.microedition.location.Location",
        "javax.microedition.amms.GlobalManager",
        "java.lang.Float",
        "java.lang.Double",
        "java.lang.ref.WeakReference",
    };

    private final Vector lines = new Vector();
    private final Screen screen = new Screen();
    private long start;
    private boolean started;

    protected void startApp() {
        if (!started) {
            started = true;
            start = System.currentTimeMillis();
            screen.setFullScreenMode(true);
            Display.getDisplay(this).setCurrent(screen);
            new Thread(screen).start();
            new Thread(this).start();
        }
    }

    protected void pauseApp() {}

    protected void destroyApp(boolean unconditional) {}

    private void say(String s) {
        synchronized (lines) {
            lines.addElement(s);
        }
    }

    public void run() {
        Display d = Display.getDisplay(this);
        say("colours " + d.numColors() + " colour " + d.isColor() + " alpha " + d.numAlphaLevels());
        say("canvas " + screen.getWidth() + "x" + screen.getHeight() + " buffered " + screen.isDoubleBuffered());
        Runtime rt = Runtime.getRuntime();
        say("heap " + rt.totalMemory() + " free " + rt.freeMemory());
        for (int i = 0; i < PROPERTIES.length; i++) {
            say(PROPERTIES[i] + " = " + System.getProperty(PROPERTIES[i]));
        }
        for (int i = 0; i < CLASSES.length; i++) {
            String yes;
            try {
                Class.forName(CLASSES[i]);
                yes = "yes";
            } catch (Throwable t) {
                yes = "no";
            }
            say(yes + " " + CLASSES[i]);
        }
        String[] protocols = Manager.getSupportedProtocols(null);
        for (int i = 0; i < protocols.length; i++) {
            say("protocol " + protocols[i]);
            String[] types = Manager.getSupportedContentTypes(protocols[i]);
            for (int j = 0; j < types.length; j++) {
                say("  " + protocols[i] + ": " + types[j]);
            }
        }
        String[] all = Manager.getSupportedContentTypes(null);
        for (int i = 0; i < all.length; i++) {
            say("type " + all[i]);
        }
        play("midi", midi(), "audio/midi");
        play("sp-midi", midi(), "audio/sp-midi");
        play("wav", wav(), "audio/x-wav");
        play("amr", amr(), "audio/amr");
        play("mp3", mp3(), "audio/mpeg");
        tones();
        try {
            Manager.playTone(ToneControl.C4, 200, 80);
            say("playTone ok");
        } catch (Throwable t) {
            say("playTone " + t);
        }
        locator("capture://video");
        locator("capture://audio");
        locator("capture://image");
        say("done after " + (System.currentTimeMillis() - start) + " ms");
    }

    /** A player of `bytes` as `type`, realized, prefetched, started, stopped and closed: how far it got. */
    private void play(String what, byte[] bytes, String type) {
        String got = "made";
        Player p = null;
        try {
            p = Manager.createPlayer(new ByteArrayInputStream(bytes), type);
            p.realize();
            got = "realized";
            p.prefetch();
            got = "prefetched";
            p.start();
            got = "started";
            Thread.sleep(600);
            p.stop();
            got = "played";
        } catch (Throwable t) {
            got = got + ", then " + t;
        }
        if (p != null) {
            try {
                p.close();
            } catch (Throwable t) {
                got = got + ", close " + t;
            }
        }
        say(what + ": " + got);
    }

    /** The tone device with a short sequence. */
    private void tones() {
        String got = "made";
        Player p = null;
        try {
            p = Manager.createPlayer(Manager.TONE_DEVICE_LOCATOR);
            p.realize();
            got = "realized";
            ToneControl c = (ToneControl) p.getControl("ToneControl");
            byte[] seq = {
                ToneControl.VERSION, 1, ToneControl.TEMPO, 30, ToneControl.C4, 8, (byte) (ToneControl.C4 + 4), 8,
                (byte) (ToneControl.C4 + 7), 8
            };
            c.setSequence(seq);
            got = "sequence set";
            p.start();
            got = "started";
            Thread.sleep(600);
            p.stop();
            got = "played";
        } catch (Throwable t) {
            got = got + ", then " + t;
        }
        if (p != null) {
            try {
                p.close();
            } catch (Throwable t) {
                got = got + ", close " + t;
            }
        }
        say("tone seq: " + got);
    }

    /** A locator realized and closed. */
    private void locator(String url) {
        String got = "made";
        try {
            Player p = Manager.createPlayer(url);
            p.realize();
            got = "realized " + p.getContentType();
            p.close();
        } catch (Throwable t) {
            got = got + ", then " + t;
        }
        say(url + ": " + got);
    }

    /** A MIDI file, format 0: a program change, then C4 for a beat (96 ticks a beat). */
    private static byte[] midi() {
        return new byte[] {
            'M', 'T', 'h', 'd', 0, 0, 0, 6, 0, 0, 0, 1, 0, 96,
            'M', 'T', 'r', 'k', 0, 0, 0, 15,
            0, (byte) 0xC0, 0, 0, (byte) 0x90, 60, 100, 96, (byte) 0x80, 60, 64, 0, (byte) 0xFF, 0x2F, 0
        };
    }

    /** A WAV: 8 kHz, 8-bit, mono, 0.25 s of a 500 Hz square. */
    private static byte[] wav() {
        int n = 2000;
        byte[] b = new byte[44 + n];
        put(b, 0, "RIFF");
        le32(b, 4, 36 + n);
        put(b, 8, "WAVEfmt ");
        le32(b, 16, 16);
        b[20] = 1;
        b[22] = 1;
        le32(b, 24, 8000);
        le32(b, 28, 8000);
        b[32] = 1;
        b[34] = 8;
        put(b, 36, "data");
        le32(b, 40, n);
        for (int i = 0; i < n; i++) {
            b[44 + i] = (byte) (((i / 8) & 1) == 0 ? 0xC0 : 0x40);
        }
        return b;
    }

    /** An AMR (narrowband) file: its magic, then ten 12.2 kbit/s frames of zero bits. */
    private static byte[] amr() {
        byte[] b = new byte[6 + 10 * 32];
        put(b, 0, "#!AMR\n");
        for (int i = 0; i < 10; i++) {
            b[6 + 32 * i] = 0x3C;
        }
        return b;
    }

    /** An MP3: four MPEG-1 Layer III frames, 128 kbit/s at 44.1 kHz, mono, every bit after the header zero. */
    private static byte[] mp3() {
        int frame = 417;
        byte[] b = new byte[4 * frame];
        for (int i = 0; i < 4; i++) {
            b[i * frame] = (byte) 0xFF;
            b[i * frame + 1] = (byte) 0xFB;
            b[i * frame + 2] = (byte) 0x90;
            b[i * frame + 3] = (byte) 0xC4;
        }
        return b;
    }

    private static void put(byte[] b, int at, String s) {
        for (int i = 0; i < s.length(); i++) {
            b[at + i] = (byte) s.charAt(i);
        }
    }

    private static void le32(byte[] b, int at, int v) {
        b[at] = (byte) v;
        b[at + 1] = (byte) (v >> 8);
        b[at + 2] = (byte) (v >> 16);
        b[at + 3] = (byte) (v >> 24);
    }

    /** The screen: the lines wrapped to its width, a page at a time, the page's number on its top line. */
    private final class Screen extends Canvas implements Runnable {
        private final Font font = Font.getFont(Font.FACE_SYSTEM, Font.STYLE_PLAIN, Font.SIZE_SMALL);

        protected void paint(Graphics g) {
            int w = getWidth();
            int h = getHeight();
            g.setColor(0xFFFFFF);
            g.fillRect(0, 0, w, h);
            g.setFont(font);
            int lh = font.getHeight();
            Vector wrapped = new Vector();
            synchronized (lines) {
                for (int i = 0; i < lines.size(); i++) {
                    wrap((String) lines.elementAt(i), w - 2, wrapped);
                }
            }
            int per = h / lh - 1;
            int pages = (wrapped.size() + per - 1) / per;
            if (pages == 0) {
                pages = 1;
            }
            int page = (int) ((System.currentTimeMillis() - start) / PAGE_MS) % pages;
            g.setColor(0x000080);
            g.fillRect(0, 0, w, lh);
            g.setColor(0xFFFFFF);
            g.drawString("probe " + (page + 1) + "/" + pages + " " + w + "x" + h, 1, 0, Graphics.TOP | Graphics.LEFT);
            g.setColor(0x000000);
            for (int i = 0; i < per; i++) {
                int k = page * per + i;
                if (k >= wrapped.size()) {
                    break;
                }
                g.drawString((String) wrapped.elementAt(k), 1, lh * (i + 1), Graphics.TOP | Graphics.LEFT);
            }
        }

        /** `s` cut into lines no wider than `w`. */
        private void wrap(String s, int w, Vector out) {
            String rest = s;
            while (rest.length() > 0) {
                int n = rest.length();
                while (n > 1 && font.stringWidth(rest.substring(0, n)) > w) {
                    n--;
                }
                out.addElement(rest.substring(0, n));
                rest = rest.substring(n);
            }
        }

        public void run() {
            for (;;) {
                repaint();
                try {
                    Thread.sleep(250);
                } catch (InterruptedException e) {
                    return;
                }
            }
        }
    }
}
