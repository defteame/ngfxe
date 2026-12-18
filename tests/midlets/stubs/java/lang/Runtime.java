// SPDX-License-Identifier: MPL-2.0
// Compile-time stub from the published CLDC 1.1 specification (JSR-139); `native` stands for "no body".
// Only the members the test MIDlets use.
package java.lang;

public class Runtime {
    private Runtime() {}

    public static native Runtime getRuntime();

    public native long freeMemory();

    public native long totalMemory();
}
