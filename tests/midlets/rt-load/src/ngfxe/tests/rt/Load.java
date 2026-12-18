// SPDX-License-Identifier: MPL-2.0
package ngfxe.tests.rt;

import javax.microedition.lcdui.Choice;
import javax.microedition.lcdui.Command;
import javax.microedition.lcdui.CommandListener;
import javax.microedition.lcdui.Display;
import javax.microedition.lcdui.Displayable;
import javax.microedition.lcdui.List;
import javax.microedition.midlet.MIDlet;

/**
 * The heavy load: a list of scenes; the one picked runs at once for its time (`RT-Seconds` in the JAD, 60 by default;
 * All `RT-All-Seconds`, 300), then shows its results until Back.
 */
public final class Load extends MIDlet implements CommandListener {
    /** The scenes, in the list's order (Play's numbers). */
    static final String[] NAMES = {"3D", "Sprites", "Pixels", "GC", "Float", "Sound", "RMS", "All"};

    private final Command exit = new Command("Exit", Command.EXIT, 1);
    private final Command back = new Command("Back", Command.BACK, 1);
    private List list;
    private Display display;

    protected void startApp() {
        if (display == null) {
            display = Display.getDisplay(this);
            list = new List("ngfxe load", Choice.IMPLICIT);
            for (int i = 0; i < NAMES.length; i++) {
                list.append(NAMES[i], null);
            }
            list.addCommand(exit);
            list.setCommandListener(this);
            display.setCurrent(list);
        }
    }

    protected void pauseApp() {}

    protected void destroyApp(boolean unconditional) {}

    public void commandAction(Command c, Displayable d) {
        if (c == List.SELECT_COMMAND) {
            int id = list.getSelectedIndex();
            long seconds = seconds(id == Play.ALL ? "RT-All-Seconds" : "RT-Seconds", id == Play.ALL ? 300 : 60);
            Play p = new Play(id, NAMES[id], seconds * 1000);
            p.addCommand(back);
            p.setCommandListener(this);
            display.setCurrent(p);
            new Thread(p).start();
        } else if (c == back) {
            display.setCurrent(list);
        } else if (c == exit) {
            notifyDestroyed();
        }
    }

    private int seconds(String key, int otherwise) {
        String v = getAppProperty(key);
        if (v == null) {
            return otherwise;
        }
        try {
            return Integer.parseInt(v.trim());
        } catch (NumberFormatException e) {
            return otherwise;
        }
    }
}
