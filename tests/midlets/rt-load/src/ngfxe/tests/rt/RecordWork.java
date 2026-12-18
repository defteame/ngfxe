// SPDX-License-Identifier: MPL-2.0
package ngfxe.tests.rt;

import javax.microedition.rms.RecordEnumeration;
import javax.microedition.rms.RecordStore;

/**
 * The record store's writes, which the phone keeps in its flash: 24 records of 1 KB added, then each step one set again
 * in place, every fourth one deleted and added anew, one read back; every 30 steps the store closed, opened again and
 * its records enumerated. The store is made afresh when the work starts.
 */
final class RecordWork {
    static final String NAME = "ngfxe-rt";
    private static final int RECORDS = 24;
    private RecordStore rs;
    private final int[] ids = new int[RECORDS];
    private int count;
    private final byte[] data = new byte[1024];
    private final byte[] read = new byte[1024];
    /** Steps done, records written, for the checksum. */
    int steps;
    int writes;
    int acc;

    void setup() throws Exception {
        try {
            RecordStore.deleteRecordStore(NAME);
        } catch (Exception e) {
            // none yet
        }
        rs = RecordStore.openRecordStore(NAME, true);
    }

    void step(int n) throws Exception {
        for (int i = 0; i < 1024; i++) {
            data[i] = (byte) (i * 7 + n);
        }
        if (count < RECORDS) {
            ids[count++] = rs.addRecord(data, 0, 1024);
        } else {
            int k = n % RECORDS;
            if ((n & 3) == 0) {
                rs.deleteRecord(ids[k]);
                ids[k] = rs.addRecord(data, 0, 1024);
            } else {
                rs.setRecord(ids[k], data, 0, 1024);
            }
        }
        writes++;
        int got = rs.getRecord(ids[n % count], read, 0);
        acc = acc * 31 + read[n & 1023] + got;
        if (n % 30 == 29) {
            rs.closeRecordStore();
            rs = RecordStore.openRecordStore(NAME, false);
            RecordEnumeration e = rs.enumerateRecords(null, null, false);
            int m = 0;
            while (e.hasNextElement()) {
                m += e.nextRecordId() & 0xFF;
            }
            e.destroy();
            acc = acc * 31 + m;
        }
        steps++;
    }

    int available() {
        try {
            return rs.getSizeAvailable();
        } catch (Exception e) {
            return -1;
        }
    }

    void finish() throws Exception {
        rs.closeRecordStore();
    }
}
