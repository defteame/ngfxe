// SPDX-License-Identifier: MPL-2.0
// Compile-time stub from the published CLDC 1.1 specification (JSR-139); `native` stands for "no body".
// Only the members the test MIDlets use.
package java.lang;

public final class Class {
    private Class() {}

    public static native Class forName(String className) throws ClassNotFoundException;

    public native String getName();

    public native boolean isInstance(Object obj);

    public native boolean isArray();

    public native boolean isInterface();
}
