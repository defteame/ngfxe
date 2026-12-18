// SPDX-License-Identifier: MPL-2.0
// Compile-time stub from the published CLDC 1.1 specification (JSR-139); `native` stands for "no body".
// Only the members the test MIDlets use.
package java.lang;

public final class System {
    private System() {}

    public static native long currentTimeMillis();

    public static native String getProperty(String key);

    public static native void arraycopy(Object src, int srcPosition, Object dst, int dstPosition, int length);
}
