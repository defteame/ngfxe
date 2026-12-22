// SPDX-License-Identifier: MPL-2.0
package com.ngfxe;

import java.io.ByteArrayInputStream;
import java.io.IOException;
import java.io.InputStream;
import java.net.HttpURLConnection;
import java.net.URL;
import java.util.LinkedHashMap;
import java.util.Map;

/**
 * A file of the registry's fetched for the page ({@link Addresses#REGISTRY}): its bytes as the server gives them. The
 * page holds each file to the size and the hash in the registry's list, as it does in a browser, where the list itself
 * is as good as the HTTPS it came by.
 *
 * <p>Nothing of Android's in here, so that `cargo xtask android test` runs on any computer.
 */
final class Registry {
  private static final int CONNECT_MS = 15_000;
  private static final int READ_MS = 30_000;

  /** What the page is answered. */
  static final class Answer {
    final int status;
    final String words;

    /** Why there is none, for the log; null where the server answered. */
    final String why;
    final Map<String, String> headers;
    final InputStream body;

    private Answer(int status, String words, String why, Map<String, String> headers, InputStream body) {
      this.status = status;
      this.words = words;
      this.why = why;
      this.headers = headers;
      this.body = body;
    }
  }

  private Registry() {}

  /**
   * The file at `url`, or the part of it that the page's own headers ask for. An answer that sends elsewhere is none:
   * no other host is asked for the registry's files. No cookie is sent or kept.
   */
  static Answer ask(String url, Map<String, String> asked) {
    Map<String, String> its = new LinkedHashMap<>();
    its.put("Access-Control-Allow-Origin", Addresses.ORIGIN);
    its.put("Access-Control-Expose-Headers", "Content-Range, Content-Length, ETag");
    try {
      HttpURLConnection c = (HttpURLConnection) new URL(url).openConnection();
      c.setConnectTimeout(CONNECT_MS);
      c.setReadTimeout(READ_MS);
      c.setInstanceFollowRedirects(false);
      c.setRequestProperty("Accept-Encoding", "identity");
      c.setRequestProperty("User-Agent", "ngfxe");
      // no If-None-Match: a web view takes no answer of "not modified"
      for (String name : new String[] {"Range", "If-Range"}) {
        String value = asked.get(name);
        if (value != null) c.setRequestProperty(name, value);
      }
      int status = c.getResponseCode();
      if (status >= 300 && status < 400) {
        c.disconnect();
        throw new IOException("the registry answered " + status);
      }
      for (String name : new String[] {"Content-Length", "Content-Range", "ETag"}) {
        String value = c.getHeaderField(name);
        if (value != null) its.put(name, value);
      }
      return status < 400
          ? new Answer(status, "OK", null, its, c.getInputStream())
          : new Answer(status, "Refused", null, its, nothing());
    } catch (IOException e) {
      return new Answer(504, "No answer", e.toString(), its, nothing());
    }
  }

  static InputStream nothing() {
    return new ByteArrayInputStream(new byte[0]);
  }
}
