// SPDX-License-Identifier: MPL-2.0
// Compile-time stub from the published MIDP 2.0 specification (JSR-118); `native` stands for "no body".
// Only the members the test MIDlets use.
package javax.microedition.lcdui;

public class StringItem extends Item {
    public StringItem(String label, String text) {}

    public native String getText();

    public native void setText(String text);
}
