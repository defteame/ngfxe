// SPDX-License-Identifier: MPL-2.0
// Compile-time stub from the published CLDC 1.1 specification (JSR-139); `native` stands for "no body".
// Only the members the test MIDlets use.
package java.io;

public abstract class InputStream {
    public InputStream() {}

    public abstract int read() throws IOException;

    public native int read(byte[] b) throws IOException;

    public native int read(byte[] b, int off, int len) throws IOException;

    public native int available() throws IOException;

    public native void close() throws IOException;
}
