// SPDX-License-Identifier: MPL-2.0
// Compile-time stub from the published Mobile Media API 1.1 specification (JSR-135); `native` stands for "no body".
// Only the members the test MIDlets use.
package javax.microedition.media;

import java.io.IOException;
import java.io.InputStream;

public final class Manager {
    public static final String TONE_DEVICE_LOCATOR = "device://tone";

    private Manager() {}

    public static native String[] getSupportedContentTypes(String protocol);

    public static native String[] getSupportedProtocols(String contentType);

    public static native Player createPlayer(String locator) throws IOException, MediaException;

    public static native Player createPlayer(InputStream stream, String type) throws IOException, MediaException;

    public static native void playTone(int note, int duration, int volume) throws MediaException;
}
