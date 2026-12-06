// SPDX-License-Identifier: MPL-2.0
// Compile-time stub from the published CLDC 1.1 specification (JSR-139); `native` stands for "no body".
package java.lang;

public class Object {
    public Object() {}

    public final native Class getClass();

    public native int hashCode();

    public native boolean equals(Object obj);

    public native String toString();

    public final native void notify();

    public final native void notifyAll();

    public final native void wait(long timeout) throws InterruptedException;

    public final native void wait(long timeout, int nanos) throws InterruptedException;

    public final native void wait() throws InterruptedException;
}
