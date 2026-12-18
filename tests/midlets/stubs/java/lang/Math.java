// SPDX-License-Identifier: MPL-2.0
// Compile-time stub from the published CLDC 1.1 specification (JSR-139); `native` stands for "no body".
// Only the members the test MIDlets use.
package java.lang;

public final class Math {
    public static final double PI = 3.141592653589793;

    private Math() {}

    public static native double sin(double a);

    public static native double cos(double a);

    public static native double sqrt(double a);

    public static native double floor(double a);
}
