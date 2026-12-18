// SPDX-License-Identifier: MPL-2.0
// Compile-time stub from the published Mobile Media API 1.1 specification (JSR-135); `native` stands for "no body".
// Only the members the test MIDlets use.
package javax.microedition.media.control;

import javax.microedition.media.Control;

public interface ToneControl extends Control {
    byte VERSION = -2;
    byte TEMPO = -3;
    byte SET_VOLUME = -8;
    byte C4 = 60;

    void setSequence(byte[] sequence);
}
