// SPDX-License-Identifier: MPL-2.0
package ngfxe.tests.lcif;

import javax.microedition.io.Connection;
import javax.microedition.io.Connector;
import javax.microedition.io.Datagram;
import javax.microedition.io.DatagramConnection;
import javax.microedition.lcdui.Command;
import javax.microedition.lcdui.CommandListener;
import javax.microedition.lcdui.Display;
import javax.microedition.lcdui.Displayable;
import javax.microedition.lcdui.Form;
import javax.microedition.midlet.MIDlet;

/**
 * The lcif probe: opens a connection to a cover's function over lcif, sends one datagram, waits for one, and shows one
 * line per step on its form: the permission ({@code checkPermission}: 1 allowed, 0 denied, -1 to be asked), the
 * connection's class or the exception that refused it, the datagram sent, the one received (in hexadecimal), the
 * close. The work runs on a separate thread: opening may ask the person first, and the system thread must not wait.
 */
public final class LcifProbe extends MIDlet implements CommandListener, Runnable {
    /** The permission for cover connections. */
    private static final String PERMISSION = "javax.microedition.io.Connector.lcif";

    /** The Fun Shell's joystick function: cover, function, version. */
    private static final String URL = "lcif://GAME/joystick/1.0";

    /** The datagram sent: "ping". */
    private static final byte[] PING = {0x70, 0x69, 0x6e, 0x67};

    /** The receive length when the connection's maximum is not in 1..1024. */
    private static final int FALLBACK_LENGTH = 64;

    private final Form form = new Form("lcif probe");
    private final Command exit = new Command("Exit", Command.EXIT, 1);
    private boolean started;

    protected void startApp() {
        if (!started) {
            started = true;
            form.addCommand(exit);
            form.setCommandListener(this);
            Display.getDisplay(this).setCurrent(form);
            new Thread(this).start();
        }
    }

    protected void pauseApp() {}

    protected void destroyApp(boolean unconditional) {}

    public void commandAction(Command c, Displayable d) {
        if (c == exit) {
            notifyDestroyed();
        }
    }

    public void run() {
        say("permission " + checkPermission(PERMISSION));
        Connection c;
        try {
            c = Connector.open(URL);
        } catch (Throwable t) {
            say("open failed " + t);
            return;
        }
        say("open " + c.getClass().getName());
        if (!(c instanceof DatagramConnection)) {
            say("not a datagram connection");
            close(c);
            return;
        }
        DatagramConnection dc = (DatagramConnection) c;
        try {
            dc.send(dc.newDatagram(PING, PING.length));
            say("sent " + PING.length);
        } catch (Throwable t) {
            say("send failed " + t);
            close(c);
            return;
        }
        try {
            int max = dc.getMaximumLength();
            say("maximum " + max);
            Datagram r = dc.newDatagram(max > 0 && max <= 1024 ? max : FALLBACK_LENGTH);
            dc.receive(r);
            say("received " + r.getLength() + ": " + hex(r.getData(), r.getOffset(), r.getLength()));
        } catch (Throwable t) {
            say("receive failed " + t);
        }
        close(c);
    }

    private void close(Connection c) {
        try {
            c.close();
            say("closed");
        } catch (Throwable t) {
            say("close failed " + t);
        }
    }

    private void say(String line) {
        form.append(line + "\n");
    }

    private static String hex(byte[] data, int offset, int length) {
        StringBuffer s = new StringBuffer(length * 3);
        for (int i = 0; i < length; i++) {
            int b = data[offset + i] & 0xff;
            if (i > 0) {
                s.append(' ');
            }
            if (b < 0x10) {
                s.append('0');
            }
            s.append(Integer.toHexString(b));
        }
        return s.toString();
    }
}
