// SPDX-License-Identifier: MPL-2.0
// Compile-time stub from the published MIDP 2.0 specification (JSR-118); `native` stands for "no body".
// Only the members the test MIDlets use.
package javax.microedition.rms;

public interface RecordEnumeration {
    int numRecords();

    int nextRecordId() throws InvalidRecordIDException;

    boolean hasNextElement();

    void destroy();
}
