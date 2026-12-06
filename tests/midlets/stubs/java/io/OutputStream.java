// SPDX-License-Identifier: MPL-2.0
// Compile-time stub from the published CLDC 1.1 specification (JSR-139); `native` stands for "no body".
// Only the members the test MIDlets use.
package java.io;

public abstract class OutputStream {
    public OutputStream() {}

    public abstract void write(int b) throws IOException;

    public native void write(byte[] b) throws IOException;

    public native void write(byte[] b, int off, int len) throws IOException;

    public native void flush() throws IOException;

    public native void close() throws IOException;
}
