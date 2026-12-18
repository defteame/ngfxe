// SPDX-License-Identifier: MPL-2.0
// Compile-time stub from the published MIDP 2.0 specification (JSR-118); `native` stands for "no body".
// Only the members the test MIDlets use.
package javax.microedition.lcdui;

public class List extends Screen implements Choice {
    public static final Command SELECT_COMMAND = null;

    public List(String title, int listType) {}

    public native int append(String stringPart, Image imagePart);

    public native int getSelectedIndex();
}
