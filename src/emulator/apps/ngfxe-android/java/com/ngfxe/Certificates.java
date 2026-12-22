// SPDX-License-Identifier: MPL-2.0
package com.ngfxe;

import java.io.ByteArrayOutputStream;
import java.io.DataOutputStream;
import java.io.IOException;
import java.security.GeneralSecurityException;
import java.security.KeyStore;
import java.security.cert.X509Certificate;
import javax.net.ssl.TrustManager;
import javax.net.ssl.TrustManagerFactory;
import javax.net.ssl.X509TrustManager;

/**
 * The certificates Android trusts servers by for this app, told to the core once in the process: the core speaks HTTPS
 * by itself, and only Android can say what a person has turned off and what an update has brought.
 */
final class Certificates {
  private static boolean told;

  private Certificates() {}

  /** Tells the core, the first time. Some hundred certificates are read: never on the main thread. */
  static synchronized void tell() {
    if (told) return;
    told = true;
    try {
      Core.trust(all(), null);
    } catch (GeneralSecurityException | IOException e) {
      Core.trust(null, String.valueOf(e.getMessage()));
    }
  }

  /** Each certificate's length in four bytes, the highest first, then the certificate (DER). */
  private static byte[] all() throws GeneralSecurityException, IOException {
    TrustManagerFactory f = TrustManagerFactory.getInstance(TrustManagerFactory.getDefaultAlgorithm());
    f.init((KeyStore) null);
    ByteArrayOutputStream bytes = new ByteArrayOutputStream(200_000);
    DataOutputStream out = new DataOutputStream(bytes);
    for (TrustManager t : f.getTrustManagers()) {
      if (!(t instanceof X509TrustManager)) continue;
      for (X509Certificate c : ((X509TrustManager) t).getAcceptedIssuers()) {
        byte[] der = c.getEncoded();
        out.writeInt(der.length);
        out.write(der);
      }
    }
    return bytes.toByteArray();
  }
}
