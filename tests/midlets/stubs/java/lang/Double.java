// SPDX-License-Identifier: MPL-2.0
// Compile-time stub from the published CLDC 1.1 specification (JSR-139); `native` stands for "no body".
// Only the members the test MIDlets use.
package java.lang;

public final class Double {
    public static native String toString(double d);

    public static native double parseDouble(String s) throws NumberFormatException;

    public static native long doubleToLongBits(double value);
}
