// SPDX-License-Identifier: MPL-2.0
// Compile-time stub from the published CLDC 1.1 specification (JSR-139); `native` stands for "no body".
// Only the members the test MIDlets use.
package java.lang;

public class Thread implements Runnable {
    public Thread() {}

    public Thread(Runnable target) {}

    public Thread(Runnable target, String name) {}

    public Thread(String name) {}

    public native void start();

    public native void run();

    public static native void sleep(long millis) throws InterruptedException;

    public static native void yield();

    public static native Thread currentThread();

    public final native void join() throws InterruptedException;
}
