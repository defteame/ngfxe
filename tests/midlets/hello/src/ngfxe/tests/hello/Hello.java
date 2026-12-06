// SPDX-License-Identifier: MPL-2.0
package ngfxe.tests.hello;

import javax.microedition.lcdui.Command;
import javax.microedition.lcdui.CommandListener;
import javax.microedition.lcdui.Display;
import javax.microedition.lcdui.Displayable;
import javax.microedition.lcdui.Form;
import javax.microedition.midlet.MIDlet;

/** Hello: a form that says hello, and Exit. It uses MIDP 1.0 alone. */
public final class Hello extends MIDlet implements CommandListener {
    private final Form form = new Form("Hello");
    private final Command exit = new Command("Exit", Command.EXIT, 1);
    private boolean started;

    protected void startApp() {
        if (!started) {
            started = true;
            form.append("Hello from the air");
            form.addCommand(exit);
            form.setCommandListener(this);
        }
        Display.getDisplay(this).setCurrent(form);
    }

    protected void pauseApp() {}

    protected void destroyApp(boolean unconditional) {}

    public void commandAction(Command c, Displayable d) {
        if (c == exit) {
            notifyDestroyed();
        }
    }
}
