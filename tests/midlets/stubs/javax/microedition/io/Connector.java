// SPDX-License-Identifier: MPL-2.0
// Compile-time stub from the published CLDC 1.1 specification (JSR-139); `native` stands for "no body".
// Only the open methods (no stream openers).
package javax.microedition.io;

import java.io.IOException;

public class Connector {
    public static final int READ = 1;
    public static final int WRITE = 2;
    public static final int READ_WRITE = 3;

    private Connector() {}

    public static native Connection open(String name) throws IOException;

    public static native Connection open(String name, int mode) throws IOException;

    public static native Connection open(String name, int mode, boolean timeouts) throws IOException;
}
