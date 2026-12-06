// SPDX-License-Identifier: MPL-2.0
package ngfxe.tests.jnet;

import java.io.InputStream;
import java.io.OutputStream;
import javax.microedition.io.Connection;
import javax.microedition.io.ConnectionNotFoundException;
import javax.microedition.io.Connector;
import javax.microedition.io.Datagram;
import javax.microedition.io.DatagramConnection;
import javax.microedition.io.HttpConnection;
import javax.microedition.io.StreamConnection;
import javax.microedition.lcdui.Command;
import javax.microedition.lcdui.CommandListener;
import javax.microedition.lcdui.Display;
import javax.microedition.lcdui.Displayable;
import javax.microedition.lcdui.Form;
import javax.microedition.midlet.MIDlet;

/**
 * Net test: each kind of connection a Java app opens, against the canned echo on echo.relay.test, one line on the
 * form for each: {@code get 200 ok} (http:// GET, the known text back), {@code post 200 ok} (http:// POST, its body
 * back), {@code tcp ok} (socket://, a line echoed), {@code udp ok} (datagram://, a datagram echoed), or what went
 * wrong (the status and the octets that came, the exception's class and message, or {@code none} where the phone
 * offers no such connection: opening it throws {@code ConnectionNotFoundException}), then {@code done}. With the JAD's
 * {@code Jnet-Accept} it also makes the GET naming that {@code Accept} itself ({@code accept 200 ok}), as an app may;
 * with {@code Jnet-Https: yes} it also tries https://. MIDP 1.0 and CLDC 1.0 alone; the work runs on its own thread,
 * since a connection may ask the person first and the system thread must not wait.
 */
public final class JNet extends MIDlet implements CommandListener, Runnable {
    /** The canned echo's name: a web server on port 80 and an echo on 7000, over TCP and UDP. */
    private static final String HOST = "echo.relay.test";

    /** What the web server answers a GET with. */
    private static final String GET_TEXT = "ngfxe get\n";

    /** The POST's body, which comes back. */
    private static final String POST_TEXT = "ngfxe post";

    /** The line the TCP echo sends back. */
    private static final String TCP_TEXT = "ngfxe tcp\r\n";

    /** The datagram the UDP echo sends back. */
    private static final String UDP_TEXT = "ngfxe udp";

    /** The most octets read of an answer. */
    private static final int READ_MAX = 512;

    private final Form form = new Form("Net test");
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
        web("get", "http://" + HOST + "/get", null, GET_TEXT, null);
        String accept = getAppProperty("Jnet-Accept");
        if (accept != null) {
            web("accept", "http://" + HOST + "/get", null, GET_TEXT, accept);
        }
        web("post", "http://" + HOST + "/post", POST_TEXT, POST_TEXT, null);
        tcp();
        udp();
        if ("yes".equals(getAppProperty("Jnet-Https"))) {
            web("https", "https://" + HOST + "/get", null, GET_TEXT, null);
        }
        say("done");
    }

    /**
     * An http:// (or https://) request: a GET, or a POST of {@code body}, with its own {@code Accept} where given; the
     * answer should be {@code want}.
     */
    private void web(String what, String url, String body, String want, String accept) {
        HttpConnection c = null;
        try {
            c = (HttpConnection) open(what, url);
            if (c == null) {
                return;
            }
            if (accept != null) {
                c.setRequestProperty("Accept", accept);
            }
            if (body != null) {
                byte[] b = body.getBytes();
                c.setRequestMethod(HttpConnection.POST);
                c.setRequestProperty("Content-Type", "text/plain");
                c.setRequestProperty("Content-Length", String.valueOf(b.length));
                OutputStream o = c.openOutputStream();
                o.write(b);
                o.close();
            }
            int code = c.getResponseCode();
            InputStream in = c.openInputStream();
            byte[] got = readAll(in);
            in.close();
            say(what + " " + code + " " + (same(got, want) ? "ok" : "got " + got.length));
        } catch (Throwable t) {
            say(what + " " + why(t));
        }
        close(c);
    }

    /** socket://: a line written, as many octets read back. */
    private void tcp() {
        StreamConnection c = null;
        try {
            c = (StreamConnection) open("tcp", "socket://" + HOST + ":7000");
            if (c == null) {
                return;
            }
            byte[] b = TCP_TEXT.getBytes();
            OutputStream o = c.openOutputStream();
            InputStream in = c.openInputStream();
            o.write(b);
            o.flush();
            byte[] got = new byte[b.length];
            int n = 0;
            while (n < got.length) {
                int k = in.read(got, n, got.length - n);
                if (k < 0) {
                    break;
                }
                n += k;
            }
            o.close();
            in.close();
            say("tcp " + (n == b.length && same(got, TCP_TEXT) ? "ok" : "got " + n));
        } catch (Throwable t) {
            say("tcp " + why(t));
        }
        close(c);
    }

    /** datagram://: one datagram sent, one received. */
    private void udp() {
        DatagramConnection c = null;
        try {
            c = (DatagramConnection) open("udp", "datagram://" + HOST + ":7000");
            if (c == null) {
                return;
            }
            byte[] b = UDP_TEXT.getBytes();
            c.send(c.newDatagram(b, b.length));
            Datagram r = c.newDatagram(64);
            c.receive(r);
            byte[] got = new byte[r.getLength()];
            byte[] data = r.getData();
            for (int i = 0; i < got.length; i++) {
                got[i] = data[r.getOffset() + i];
            }
            say("udp " + (same(got, UDP_TEXT) ? "ok" : "got " + got.length));
        } catch (Throwable t) {
            say("udp " + why(t));
        }
        close(c);
    }

    /** Opens {@code url}; null, having said {@code <what> none}, where the phone offers no such connection. */
    private Connection open(String what, String url) throws java.io.IOException {
        try {
            return Connector.open(url);
        } catch (ConnectionNotFoundException e) {
            say(what + " none");
            return null;
        }
    }

    private static byte[] readAll(InputStream in) throws java.io.IOException {
        byte[] buf = new byte[READ_MAX];
        int n = 0;
        while (n < buf.length) {
            int k = in.read(buf, n, buf.length - n);
            if (k < 0) {
                break;
            }
            n += k;
        }
        byte[] out = new byte[n];
        for (int i = 0; i < n; i++) {
            out[i] = buf[i];
        }
        return out;
    }

    /** An exception's class without its package, and its message. */
    private static String why(Throwable t) {
        String name = t.getClass().getName();
        name = name.substring(name.lastIndexOf('.') + 1);
        String m = t.getMessage();
        return m == null ? name : name + " " + m;
    }

    private static boolean same(byte[] got, String want) {
        byte[] w = want.getBytes();
        if (got.length != w.length) {
            return false;
        }
        for (int i = 0; i < w.length; i++) {
            if (got[i] != w[i]) {
                return false;
            }
        }
        return true;
    }

    private static void close(Connection c) {
        if (c != null) {
            try {
                c.close();
            } catch (Throwable t) {
                // closed already
            }
        }
    }

    private void say(String line) {
        form.append(line + "\n");
    }
}
