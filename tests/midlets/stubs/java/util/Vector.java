// SPDX-License-Identifier: MPL-2.0
// Compile-time stub from the published CLDC 1.1 specification (JSR-139); `native` stands for "no body".
// Only the members the test MIDlets use.
package java.util;

public class Vector {
    public Vector() {}

    public native void addElement(Object obj);

    public native Object elementAt(int index);

    public native void removeElementAt(int index);

    public native void removeAllElements();

    public native int size();
}
