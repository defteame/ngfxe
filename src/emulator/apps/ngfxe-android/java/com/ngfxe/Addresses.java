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

  /**
   * ngfxe's registry. It answers the pages of the two hosted sites and no other page, and the PC app's core as it is:
   * so for the page's own core the app asks, as the native core does for itself.
   */
  static final String REGISTRY = "https://files.ngfxe.com/";

  /** What the page's own rules get added in the app: no frame in it, and no form that leaves it. */
  static final String NO_WAY_OUT = "frame-src 'none'; form-action 'none'";

  /** What becomes of a request. */
  enum Way {
    /** Answered from the app's own files. */
    APP,
    /** Asked of the registry by the app. */
    REGISTRY,
    /** Left to the network, as a browser's page has it. */
    NETWORK,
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
   * What becomes of a request for `url`. `page`: it would be shown in the place of the app's page. `nativeCore`: the
   * page is over the native core, which reaches the network itself; the page then has no business there.
   */
  static Way of(String url, String method, boolean page, boolean nativeCore) {
    if (ours(url)) return Way.APP;
    if (page) return Way.STAYS;
    if (nativeCore) return Way.REFUSED;
    return url.startsWith(REGISTRY) && "GET".equals(method) ? Way.REGISTRY : Way.NETWORK;
  }
}
