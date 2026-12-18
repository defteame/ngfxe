// SPDX-License-Identifier: MPL-2.0
package ngfxe.tests.rt;

import java.io.ByteArrayInputStream;
import javax.microedition.media.Manager;
import javax.microedition.media.Player;
import javax.microedition.media.control.ToneControl;

/**
 * Sound while the scene animates, with MMAPI: a heavy MIDI tune made here (16 channels, four-note chords and runs of
 * sixteenths on every melodic channel, drums, bends and controllers: more voices at once than the synthesiser has) looped
 * by a Player; the phone mixes nothing, so every 15 s the tune stops for a tone sequence on the tone device (2.5 s), then
 * goes on.
 */
final class Music {
    /** The tune's ticks a beat, its beats, its tempo. */
    private static final int PPQ = 96;
    private static final int BEATS = 32;
    private static final int BPM = 150;

    /** The interlude: a bar of sixteenths, two seconds at 120 beats a minute. */
    private static final byte[] SEQ = {
        ToneControl.VERSION, 1, ToneControl.TEMPO, 30, ToneControl.SET_VOLUME, 100,
        60, 4, 64, 4, 67, 4, 72, 4, 76, 4, 72, 4, 67, 4, 64, 4,
        62, 4, 65, 4, 69, 4, 74, 4, 77, 4, 74, 4, 69, 4, 65, 4
    };

    private Player midi;
    private Player tone;
    private boolean interlude;
    private long since;
    /** Changes between the tune and the interlude, and what went wrong. */
    int switches;
    int errors;
    String last;

    void start(long now) throws Exception {
        byte[] tune = tune();
        midi = Manager.createPlayer(new ByteArrayInputStream(tune), "audio/midi");
        midi.realize();
        midi.prefetch();
        midi.setLoopCount(-1);
        midi.start();
        since = now;
    }

    /** The scene's clock now: the interlude begins or ends when it is due. */
    void tick(long now) {
        if (!interlude && now - since >= 15000) {
            try {
                midi.stop();
            } catch (Throwable t) {
                errors++;
                last = "stop " + t;
            }
            try {
                tone = Manager.createPlayer(Manager.TONE_DEVICE_LOCATOR);
                tone.realize();
                ((ToneControl) tone.getControl("ToneControl")).setSequence(SEQ);
                tone.start();
            } catch (Throwable t) {
                errors++;
                last = "tone " + t;
            }
            interlude = true;
            since = now;
            switches++;
        } else if (interlude && now - since >= 2500) {
            if (tone != null) {
                tone.close();
                tone = null;
            }
            try {
                midi.start();
            } catch (Throwable t) {
                errors++;
                last = "start " + t;
            }
            interlude = false;
            since = now;
            switches++;
        }
    }

    void stop() {
        if (tone != null) {
            tone.close();
        }
        if (midi != null) {
            midi.close();
        }
    }

    /** The tune: a type 1 MIDI file, a tempo track and 16 channel tracks, running status, notes ended by velocity 0. */
    static byte[] tune() {
        Bytes b = new Bytes(40000);
        b.ascii("MThd");
        b.u32(6);
        b.u16(1);
        b.u16(17);
        b.u16(PPQ);
        int at = b.track();
        int us = 60000000 / BPM;
        b.vlq(0);
        b.put(0xFF);
        b.put(0x51);
        b.put(3);
        b.put(us >> 16);
        b.put(us >> 8);
        b.put(us);
        b.end(at);
        for (int ch = 0; ch < 16; ch++) {
            at = b.track();
            if (ch == 9) {
                drums(b);
            } else {
                melodic(b, ch);
            }
            b.end(at);
        }
        return b.bytes();
    }

    private static void melodic(Bytes b, int ch) {
        int on = 0x90 | ch;
        b.event(0, 0xC0 | ch, (ch * 8 + 1) % 128, -1);
        b.event(0, 0xB0 | ch, 7, 100);
        int root = 36 + (ch * 5) % 36;
        int last = 0;
        for (int beat = 0; beat < BEATS; beat++) {
            int t = beat * PPQ;
            int[] chord = {root + (beat % 4) * 2, root + (beat % 4) * 2 + 4, root + (beat % 4) * 2 + 7,
                root + (beat % 4) * 2 + 11};
            for (int k = 0; k < 4; k++) {
                b.event(t - last, on, chord[k], 90);
                last = t;
            }
            for (int s = 0; s < 4; s++) {
                int ts = t + s * PPQ / 4;
                int note = root + 12 + ((beat * 4 + s) * 7) % 24;
                if (s == 2) {
                    int bend = 0x2000 + ((beat % 8) - 4) * 0x200;
                    b.event(ts - last, 0xE0 | ch, bend & 0x7F, bend >> 7);
                    b.event(0, 0xB0 | ch, 10, (beat * 16 + ch * 8) % 128);
                    b.event(0, 0xB0 | ch, 1, (beat * 9) % 128);
                    last = ts;
                }
                b.event(ts - last, on, note, 80);
                last = ts;
                if (s == 3) {
                    b.event(t + PPQ - 6 - last, on, chord[0], 0);
                    b.event(0, on, chord[1], 0);
                    b.event(0, on, chord[2], 0);
                    b.event(0, on, chord[3], 0);
                    last = t + PPQ - 6;
                }
                int off = ts + PPQ / 4 - 3;
                b.event(off - last, on, note, 0);
                last = off;
            }
        }
    }

    private static void drums(Bytes b) {
        int last = 0;
        for (int s = 0; s < BEATS * 4; s++) {
            int t = s * PPQ / 4;
            int[] notes = (s & 1) == 0 ? new int[] {36, 38, 42} : new int[] {42, 46};
            for (int k = 0; k < notes.length; k++) {
                b.event(t - last, 0x99, notes[k], 110);
                last = t;
            }
            for (int k = 0; k < notes.length; k++) {
                b.event(t + 20 - last, 0x99, notes[k], 0);
                last = t + 20;
            }
        }
    }

    /** A growing byte array with the MIDI file's ways of writing. */
    private static final class Bytes {
        private byte[] a;
        private int n;
        private int status = -1;

        Bytes(int size) {
            a = new byte[size];
        }

        void put(int v) {
            if (n == a.length) {
                byte[] bigger = new byte[a.length * 2];
                System.arraycopy(a, 0, bigger, 0, n);
                a = bigger;
            }
            a[n++] = (byte) v;
        }

        void ascii(String s) {
            for (int i = 0; i < s.length(); i++) {
                put(s.charAt(i));
            }
        }

        void u32(int v) {
            put(v >> 24);
            put(v >> 16);
            put(v >> 8);
            put(v);
        }

        void u16(int v) {
            put(v >> 8);
            put(v);
        }

        void vlq(int v) {
            if (v >= 1 << 21) {
                put(0x80 | (v >> 21));
            }
            if (v >= 1 << 14) {
                put(0x80 | ((v >> 14) & 0x7F));
            }
            if (v >= 1 << 7) {
                put(0x80 | ((v >> 7) & 0x7F));
            }
            put(v & 0x7F);
        }

        /** A channel event after `delta` ticks, its status left out when the last one's is the same; `d2` -1: none. */
        void event(int delta, int st, int d1, int d2) {
            vlq(delta);
            if (st != status) {
                put(st);
                status = st;
            }
            put(d1);
            if (d2 >= 0) {
                put(d2);
            }
        }

        /** A track begun: its length's place. */
        int track() {
            ascii("MTrk");
            int at = n;
            u32(0);
            status = -1;
            return at;
        }

        /** The track ended and its length written at `at`. */
        void end(int at) {
            vlq(0);
            put(0xFF);
            put(0x2F);
            put(0);
            int len = n - at - 4;
            a[at] = (byte) (len >> 24);
            a[at + 1] = (byte) (len >> 16);
            a[at + 2] = (byte) (len >> 8);
            a[at + 3] = (byte) len;
            status = -1;
        }

        byte[] bytes() {
            byte[] out = new byte[n];
            System.arraycopy(a, 0, out, 0, n);
            return out;
        }
    }
}
