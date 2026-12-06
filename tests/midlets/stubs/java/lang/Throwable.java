// SPDX-License-Identifier: MPL-2.0
// Compile-time stub from the published CLDC 1.1 specification (JSR-139); `native` stands for "no body".
package java.lang;

public class Throwable {
    public Throwable() {}

    public Throwable(String message) {}

    public native String getMessage();

    public native String toString();

    public native void printStackTrace();
}
