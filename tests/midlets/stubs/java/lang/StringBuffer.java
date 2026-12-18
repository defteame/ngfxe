// SPDX-License-Identifier: MPL-2.0
// Compile-time stub from the published CLDC 1.1 specification (JSR-139); `native` stands for "no body".
// Only the members the test MIDlets and javac's string concatenation (class version 47) use.
package java.lang;

public final class StringBuffer {
    public StringBuffer() {}

    public StringBuffer(int length) {}

    public StringBuffer(String str) {}

    public native int length();

    public native StringBuffer append(Object obj);

    public native StringBuffer append(String str);

    public native StringBuffer append(char c);

    public native StringBuffer append(int i);

    public native StringBuffer append(long l);

    public native StringBuffer append(boolean b);

    public native String toString();

    public native StringBuffer reverse();
}
