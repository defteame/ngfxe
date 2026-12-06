// SPDX-License-Identifier: MPL-2.0
// Compile-time stub from the published CLDC 1.1 specification (JSR-139); `native` stands for "no body".
package javax.microedition.io;

public interface ContentConnection extends StreamConnection {
    String getType();

    String getEncoding();

    long getLength();
}
