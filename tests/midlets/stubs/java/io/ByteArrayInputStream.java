// SPDX-License-Identifier: MPL-2.0
// Compile-time stub from the published CLDC 1.1 specification (JSR-139); `native` stands for "no body".
// Only the members the test MIDlets use.
package java.io;

public class ByteArrayInputStream extends InputStream {
    public ByteArrayInputStream(byte[] buf) {}

    public ByteArrayInputStream(byte[] buf, int offset, int length) {}

    public native int read();
}
