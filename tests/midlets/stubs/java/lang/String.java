// SPDX-License-Identifier: MPL-2.0
// Compile-time stub from the published CLDC 1.1 specification (JSR-139); `native` stands for "no body".
// Only the members the test MIDlets use.
package java.lang;

public final class String {
    public String() {}

    public String(byte[] bytes) {}

    public String(byte[] bytes, int off, int len) {}

    public String(char[] value) {}

    public String(String value) {}

    public native int length();

    public native char charAt(int index);

    public native byte[] getBytes();

    public native String substring(int beginIndex);

    public native String substring(int beginIndex, int endIndex);

    public native int indexOf(int ch);

    public native int lastIndexOf(int ch);

    public static native String valueOf(Object obj);

    public static native String valueOf(char c);

    public static native String valueOf(int i);

    public static native String valueOf(long l);

    public static native String valueOf(boolean b);

    public native String toUpperCase();

    public native String trim();
}
