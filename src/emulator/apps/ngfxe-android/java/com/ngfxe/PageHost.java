// SPDX-License-Identifier: MPL-2.0
package com.ngfxe;

import android.annotation.SuppressLint;
import android.app.Activity;
import android.content.ActivityNotFoundException;
import android.content.Intent;
import android.content.pm.PackageInfo;
import android.graphics.Color;
import android.net.Uri;
import android.util.Log;
import android.view.ViewGroup;
import android.webkit.ConsoleMessage;
import android.webkit.JsResult;
import android.webkit.RenderProcessGoneDetail;
import android.webkit.ServiceWorkerClient;
import android.webkit.ServiceWorkerController;
import android.webkit.WebChromeClient;
import android.webkit.WebResourceRequest;
import android.webkit.WebResourceResponse;
import android.webkit.WebSettings;
import android.webkit.WebView;
import android.webkit.WebViewClient;
import androidx.webkit.JavaScriptReplyProxy;
import androidx.webkit.WebViewCompat;
import androidx.webkit.WebViewFeature;
import java.io.BufferedReader;
import java.io.IOException;
import java.io.InputStream;
import java.io.InputStreamReader;
import java.util.Collections;
import java.util.LinkedHashMap;
import java.util.Map;
import java.util.Set;

/** One web view with the page in it: the page's files answered from the app, its ways out, its end. */
@SuppressLint("ViewConstructor")
final class PageHost {
  /** The shell's own port, on every page: by its name the page knows that it is in the app. */
  private static final String SHELL = "ngfxeShell";

  private static final Set<String> OURS = Collections.singleton(Addresses.ORIGIN);

  private static final String POLICY = "Content-Security-Policy";

  /** What the shell is told. */
  interface Owner {
    /** The page's process is gone, and its web view with it. */
    void pageGone(boolean crashed);

    /** The page wants Android's own bars away, or there. */
    void bars(boolean away);

    /** The next Back is the page's ({@link #back}), or Android's own. */
    void backIsThePages(boolean its);
  }

  final WebView web;
  private final Activity activity;
  private final Owner owner;
  private final Bridge bridge;
  private final Map<String, Map<String, String>> rules;

  /** The way back over the shell's port, from the page's first word on. */
  private JavaScriptReplyProxy shell;

  /** Why this device's web view cannot show the page, in the person's words; null where it can. */
  static String lacking(boolean nativeCore) {
    PackageInfo p = WebView.getCurrentWebViewPackage();
    if (p == null) return "ngfxe needs Android System WebView. It is missing or turned off on this device.";
    boolean can = WebViewFeature.isFeatureSupported(WebViewFeature.WEB_MESSAGE_LISTENER)
        && (!nativeCore || WebViewFeature.isFeatureSupported(WebViewFeature.WEB_MESSAGE_ARRAY_BUFFER));
    if (can) return null;
    return "ngfxe needs a newer Android System WebView. Yours is version " + p.versionName
        + ", it needs 116 or later. Update it in your app store, then open ngfxe again.";
  }

  /** A web view with the page on its way. `bridge`: its way to the native core, or null over the page's own. */
  @SuppressLint("SetJavaScriptEnabled")
  PageHost(Activity activity, Owner owner, Bridge bridge) throws IOException {
    this.activity = activity;
    this.owner = owner;
    this.bridge = bridge;
    rules = rules(activity);
    web = new WebView(activity);
    web.setBackgroundColor(Color.TRANSPARENT);
    WebSettings s = web.getSettings();
    s.setJavaScriptEnabled(true);
    s.setDomStorageEnabled(true);
    s.setAllowFileAccess(false);
    s.setAllowContentAccess(false);
    s.setMixedContentMode(WebSettings.MIXED_CONTENT_NEVER_ALLOW);
    s.setMediaPlaybackRequiresUserGesture(false);
    // over the native core the page has no business on the network: the core reaches it
    s.setBlockNetworkLoads(bridge != null);
    WebViewCompat.addWebMessageListener(
        web, SHELL, OURS, (view, message, origin, mainFrame, proxy) -> {
          if (!mainFrame) return;
          shell = proxy;
          said(message.getData());
        });
    if (bridge != null) WebViewCompat.addWebMessageListener(web, Bridge.NAME, OURS, bridge);
    web.setWebViewClient(new Client());
    // what a worker of the page's asks for comes this way, though the page has no service worker
    ServiceWorkerController workers = ServiceWorkerController.getInstance();
    workers.getServiceWorkerWebSettings().setBlockNetworkLoads(bridge != null);
    workers.setServiceWorkerClient(new Workers());
    web.setWebChromeClient(new Chrome());
    web.loadUrl(Addresses.ORIGIN + Addresses.PAGE);
  }

  /** The web view taken away, its page with it. */
  void close() {
    if (bridge != null) bridge.close();
    ViewGroup in = (ViewGroup) web.getParent();
    if (in != null) in.removeView(web);
    web.destroy();
  }

  /** A word of the page's to the shell (`@ngfxe/host-web`'s android.ts, `ShellWord`). */
  private void said(String word) {
    if (word == null) return;
    switch (word) {
      case "!bars away":
        owner.bars(true);
        break;
      case "!bars there":
        owner.bars(false);
        break;
      case "!back page":
        owner.backIsThePages(true);
        break;
      case "!back away":
        owner.backIsThePages(false);
        break;
      default:
        Log.w(NgfxeApp.TAG, "the page said a word the shell does not know");
    }
  }

  /** Back was pressed, and it is the page's. */
  void back() {
    if (shell != null) shell.postMessage("!back");
  }

  private final class Client extends WebViewClient {
    @Override
    public WebResourceResponse shouldInterceptRequest(WebView view, WebResourceRequest request) {
      return answer(request);
    }

    /** Links out open in the person's browser; the page itself stays. */
    @Override
    public boolean shouldOverrideUrlLoading(WebView view, WebResourceRequest request) {
      Uri to = request.getUrl();
      if (Addresses.ours(to.toString())) return false;
      if (Addresses.browsers(to.toString())) {
        try {
          activity.startActivity(new Intent(Intent.ACTION_VIEW, to).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK));
        } catch (ActivityNotFoundException e) {
          Log.w(NgfxeApp.TAG, "no browser on this device");
        }
      }
      return true;
    }

    @Override
    public boolean onRenderProcessGone(WebView view, RenderProcessGoneDetail detail) {
      close();
      owner.pageGone(detail.didCrash());
      return true;
    }
  }

  private final class Workers extends ServiceWorkerClient {
    @Override
    public WebResourceResponse shouldInterceptRequest(WebResourceRequest request) {
      return answer(request);
    }
  }

  private static final class Chrome extends WebChromeClient {
    /**
     * The page asks before it is left while a Nokia runs. Here it is never left: a link out opens in the browser, and
     * the page goes on. So the question is answered for the person, who would be asked at every link.
     */
    @Override
    public boolean onJsBeforeUnload(WebView view, String url, String message, JsResult result) {
      result.confirm();
      return true;
    }

    @Override
    public boolean onConsoleMessage(ConsoleMessage m) {
      if (m.messageLevel().ordinal() >= ConsoleMessage.MessageLevel.WARNING.ordinal()) {
        Log.println(
            m.messageLevel() == ConsoleMessage.MessageLevel.ERROR ? Log.ERROR : Log.WARN,
            NgfxeApp.TAG,
            m.message() + " (" + m.sourceId() + ":" + m.lineNumber() + ")");
      }
      return true;
    }
  }

  private WebResourceResponse answer(WebResourceRequest request) {
    String url = request.getUrl().toString();
    switch (Addresses.of(url, request.getMethod(), request.isForMainFrame(), bridge != null)) {
      case APP:
        return file(request.getUrl());
      case REGISTRY:
        Registry.Answer a = Registry.ask(url, request.getRequestHeaders());
        if (a.why != null) Log.w(NgfxeApp.TAG, "the registry did not answer: " + a.why);
        String of = String.valueOf(request.getUrl().getPath());
        return new WebResourceResponse(type(of), null, a.status, a.words, a.headers, a.body);
      case NETWORK:
        return null;
      case STAYS:
        // the one answer after which a web view goes nowhere; links came to shouldOverrideUrlLoading before this
        Log.w(NgfxeApp.TAG, "a page from outside was not loaded");
        return answer(204, "No Content", "", Registry.nothing());
      default:
        return answer(403, "Refused", "", Registry.nothing());
    }
  }

  /** A file of the page's, from the app; 404 for one it does not have. */
  private WebResourceResponse file(Uri u) {
    String path = String.valueOf(u.getPath());
    if (!path.startsWith(Addresses.PAGE) || path.contains("..")) return missing();
    path = path.substring(Addresses.PAGE.length() - 1);
    if (path.endsWith("/")) path += "index.html";
    try {
      return answer(200, "OK", path, activity.getAssets().open("web/app" + path));
    } catch (IOException e) {
      return missing();
    }
  }

  private WebResourceResponse missing() {
    return answer(404, "Not Found", "", Registry.nothing());
  }

  private WebResourceResponse answer(int status, String words, String path, InputStream body) {
    return new WebResourceResponse(type(path), null, status, words, headers(path), body);
  }

  /**
   * The site's own rules for its headers (`_headers`, as a static host reads it): a path, or a path's start before `*`,
   * then its headers on indented lines. For each path in its order; a later rule's header takes an earlier one's place.
   */
  private static Map<String, Map<String, String>> rules(Activity activity) throws IOException {
    Map<String, Map<String, String>> all = new LinkedHashMap<>();
    try (BufferedReader r =
        new BufferedReader(new InputStreamReader(activity.getAssets().open("web/app/_headers")))) {
      Map<String, String> of = null;
      for (String line; (line = r.readLine()) != null; ) {
        int colon = line.indexOf(": ");
        if (line.startsWith("/")) all.put(line.trim(), of = new LinkedHashMap<>());
        else if (of != null && colon > 0) of.put(line.substring(0, colon).trim(), line.substring(colon + 2).trim());
      }
    }
    if (!all.containsKey("/*")) throw new IOException("_headers has no rule for every path");
    return all;
  }

  /** The headers of a file at `path`, from the page's own root. */
  private Map<String, String> headers(String path) {
    Map<String, String> its = new LinkedHashMap<>();
    for (Map.Entry<String, Map<String, String>> rule : rules.entrySet()) {
      String of = rule.getKey();
      boolean fits = of.endsWith("*") ? path.startsWith(of.substring(0, of.length() - 1)) : path.equals(of);
      if (fits) its.putAll(rule.getValue());
    }
    // two policies in one header: both hold
    its.merge(POLICY, Addresses.NO_WAY_OUT, (site, app) -> site + ", " + app);
    // the files change with the installed version alone, at the same address
    its.put("Cache-Control", "no-cache");
    return its;
  }

  private static String type(String path) {
    switch (path.substring(path.lastIndexOf('.') + 1)) {
      case "html":
        return "text/html";
      case "js":
      case "mjs":
        return "text/javascript";
      case "css":
        return "text/css";
      case "wasm":
        return "application/wasm";
      case "json":
        return "application/json";
      case "webmanifest":
        return "application/manifest+json";
      case "svg":
        return "image/svg+xml";
      case "png":
        return "image/png";
      case "jpg":
        return "image/jpeg";
      case "webp":
        return "image/webp";
      case "txt":
      case "":
        return "text/plain";
      default:
        return "application/octet-stream";
    }
  }
}
