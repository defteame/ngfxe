// SPDX-License-Identifier: MPL-2.0
// Compile-time stub from the published MIDP 2.0 specification (JSR-118); `native` stands for "no body".
// Only the members the test MIDlets use.
package javax.microedition.lcdui;

public class Form extends Screen {
    public Form(String title) {}

    public native int append(Item item);

    public native int append(String str);

    public native void insert(int itemNum, Item item);

    public native void delete(int itemNum);

    public native void deleteAll();

    public native void set(int itemNum, Item item);

    public native Item get(int itemNum);

    public native int size();
}
