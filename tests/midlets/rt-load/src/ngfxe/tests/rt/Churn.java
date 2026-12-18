// SPDX-License-Identifier: MPL-2.0
package ngfxe.tests.rt;

import java.util.Hashtable;
import java.util.Vector;

/**
 * Allocation and the collector's work: each step makes 200 strings by concatenation and puts them in a Hashtable
 * (the oldest dropped past 600, a Vector keeping their order), looks 200 up, builds a long StringBuffer and turns it
 * about, and makes and drops arrays and a Vector of boxed numbers. Nothing is kept but the table, so the 1 MB heap is
 * collected again and again.
 */
final class Churn {
    private final Hashtable table = new Hashtable();
    private final Vector keys = new Vector();
    /** Steps done. */
    int steps;
    /** What the steps found, for the checksum. */
    int acc;

    void step(int n) {
        for (int i = 0; i < 200; i++) {
            String k = "k" + (n * 200 + i) + ":" + (i * 7919 % 1000);
            table.put(k, new Integer(n + i));
            keys.addElement(k);
            if (keys.size() > 600) {
                table.remove(keys.elementAt(0));
                keys.removeElementAt(0);
            }
        }
        int found = 0;
        int size = keys.size();
        for (int i = 0; i < 200; i++) {
            Object v = table.get(keys.elementAt((i * 37 + n) % size));
            if (v != null) {
                found += ((Integer) v).intValue() & 7;
            }
        }
        StringBuffer sb = new StringBuffer();
        for (int i = 0; i < 60; i++) {
            sb.append(i * n).append(',').append((char) ('a' + (i % 26)));
        }
        String s = sb.reverse().toString().toUpperCase();
        int len = 0;
        for (int i = 0; i < 40; i++) {
            int[] a = new int[64 + (i & 15) * 8];
            a[0] = i;
            len += a.length + a[0];
        }
        Vector tmp = new Vector();
        for (int i = 0; i < 100; i++) {
            tmp.addElement(new Integer(i * n));
        }
        len += tmp.size();
        tmp.removeAllElements();
        acc = acc * 31 + found + s.length() + len + table.size();
        steps++;
    }

    int size() {
        return table.size();
    }
}
