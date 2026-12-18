// SPDX-License-Identifier: MPL-2.0
// Compile-time stub from the published CLDC 1.1 specification (JSR-139); `native` stands for "no body".
// Only the members the test MIDlets use.
package java.lang;

public final class Float {
    public static native String toString(float f);

    public static native float parseFloat(String s) throws NumberFormatException;

    public static native int floatToIntBits(float value);
}
