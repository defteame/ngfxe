// SPDX-License-Identifier: MPL-2.0
// Compile-time stub from the published CLDC 1.1 specification (JSR-139); `native` stands for "no body".
// Only the members the test MIDlets use.
package java.util;

public class Hashtable {
    public Hashtable() {}

    public native int size();

    public native Object get(Object key);

    public native Object put(Object key, Object value);

    public native Object remove(Object key);
}
