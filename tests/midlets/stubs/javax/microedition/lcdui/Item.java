// SPDX-License-Identifier: MPL-2.0
// Compile-time stub from the published MIDP 2.0 specification (JSR-118); `native` stands for "no body".
// Only the members the test MIDlets use.
package javax.microedition.lcdui;

public abstract class Item {
    Item() {}

    public native void setLabel(String label);

    public native String getLabel();
}
