// SPDX-License-Identifier: MPL-2.0
// Compile-time stub from the published CLDC 1.1 specification (JSR-139); `native` stands for "no body".
// Only the members the test MIDlets use.
package javax.microedition.io;

import java.io.IOException;
import java.io.OutputStream;

public interface OutputConnection extends Connection {
    OutputStream openOutputStream() throws IOException;
}
