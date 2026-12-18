// SPDX-License-Identifier: MPL-2.0
// Compile-time stub from the published Mobile Media API 1.1 specification (JSR-135); `native` stands for "no body".
// Only the members the test MIDlets use.
package javax.microedition.media;

public interface Player extends Controllable {
    void realize() throws MediaException;

    void prefetch() throws MediaException;

    void start() throws MediaException;

    void stop() throws MediaException;

    void close();

    String getContentType();

    void setLoopCount(int count);
}
