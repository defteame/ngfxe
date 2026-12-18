// SPDX-License-Identifier: MPL-2.0
// Compile-time stub from the published CLDC 1.1 specification (JSR-139); `native` stands for "no body".
// Only the members the test MIDlets use.
package java.lang;

public final class Integer {
    public static final int MIN_VALUE = 0x80000000;
    public static final int MAX_VALUE = 0x7fffffff;

    public Integer(int value) {}

    public native int intValue();

    public static native String toString(int i);

    public static native String toHexString(int i);

    public static native int parseInt(String s) throws NumberFormatException;
}
