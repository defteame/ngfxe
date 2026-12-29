// SPDX-License-Identifier: MPL-2.0
package com.ngfxe;

import java.util.Locale;

/**
 * Which address is whose. The web view shows the app's own page and nothing else: a link out of it opens in the
 * person's browser. On that rests that Google's Safe Browsing is off in the manifest, which would look up pages from
 * outside and has none to look up here.
 *
 * <p>Nothing of Android's in here, so that `cargo xtask android test` runs on any computer.
 */
final class Addresses {
  /**
   * The page's address. The page's storage hangs on it, so it never changes.
   *
   * <p>No such host exists, and none may ever be made to serve anything else: the app answers for this address itself,
   * and a real site under it would be another page with the same name.
   */
  static final String ORIGIN = "https://in-app.ngfxe.com";

  /** Where the page is at its address, as on the hosted site. */
  static final String PAGE = "/app/";

  /** What the page's own rules get added in the app: no frame in it, and no form that leaves it. */
  static final String NO_WAY_OUT = "frame-src 'none'; form-action 'none'";

  /** What becomes of a request. */
  enum Way {
    /** Answered from the app's own files. */
    APP,
    /** Not answered; nothing goes out. */
    REFUSED,
    /** A page from outside, in the place of the app's: not loaded, and the app's stays. */
    STAYS
  }

  private Addresses() {}

  static boolean ours(String url) {
    return url.startsWith(ORIGIN + "/");
  }

  /** Whether a link to `url` opens in the person's browser. No other kind of address is handed to another app. */
  static boolean browsers(String url) {
    String low = url.toLowerCase(Locale.ROOT);
    return !ours(url) && (low.startsWith("https://") || low.startsWith("http://"));
  }

  /**
   * What becomes of a request for `url`. `page`: it would be shown in the place of the app's page. The core reaches the
   * network itself; the page has no business there.
   */
  static Way of(String url, boolean page) {
    if (ours(url)) return Way.APP;
    return page ? Way.STAYS : Way.REFUSED;
  }
}
