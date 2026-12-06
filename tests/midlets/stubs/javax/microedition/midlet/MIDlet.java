// SPDX-License-Identifier: MPL-2.0
// Compile-time stub from the published MIDP 2.0 specification (JSR-118); `native` stands for "no body".
package javax.microedition.midlet;

import javax.microedition.io.ConnectionNotFoundException;

public abstract class MIDlet {
    protected MIDlet() {}

    protected abstract void startApp() throws MIDletStateChangeException;

    protected abstract void pauseApp();

    protected abstract void destroyApp(boolean unconditional) throws MIDletStateChangeException;

    public final native void notifyDestroyed();

    public final native void notifyPaused();

    public final native String getAppProperty(String key);

    public final native void resumeRequest();

    public final native boolean platformRequest(String URL) throws ConnectionNotFoundException;

    public final native int checkPermission(String permission);
}
