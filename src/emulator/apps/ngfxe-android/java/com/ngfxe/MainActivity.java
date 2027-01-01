// SPDX-License-Identifier: MPL-2.0
package com.ngfxe;

import android.app.Activity;
import android.content.Intent;
import android.content.pm.ActivityInfo;
import android.content.pm.ApplicationInfo;
import android.graphics.Insets;
import android.media.AudioManager;
import android.net.Uri;
import android.os.Build;
import android.os.Bundle;
import android.os.SystemClock;
import android.system.ErrnoException;
import android.system.Os;
import android.util.Log;
import android.util.TypedValue;
import android.view.Gravity;
import android.view.KeyEvent;
import android.view.MotionEvent;
import android.view.View;
import android.view.WindowInsets;
import android.view.WindowManager;
import android.webkit.ValueCallback;
import android.webkit.WebView;
import android.widget.Button;
import android.widget.FrameLayout;
import android.widget.LinearLayout;
import android.widget.TextView;
import java.io.IOException;
import java.util.ArrayDeque;

/**
 * The one window: a page in it, and the app in and out of sight. The core is the process's, not this window's: Android
 * makes a new window over a living process when it likes, and the page of that one goes on where this one's was.
 */
public final class MainActivity extends Activity implements PageHost.Owner {
  /** How long the main thread waits for the phone's state and moment as the app goes out of sight. */
  private static final int LEAVE_MS = 1500;

  /** A page whose process ends this often in this time is not loaded again until the person says so. */
  private static final int DEATHS = 3;
  private static final long DEATHS_WITHIN_MS = 60_000;

  /** The screen stays on for a running phone until nobody has touched the device for this long. */
  private static final long SCREEN_ON_MS = 10 * 60_000;

  /**
   * What a debug build may be started with, by a test over the cable: a flash image to list, no sound, the device's
   * vibration (without it a debug build never vibrates, {@link PageHost#STILL}), the screen's rate in pictures a second,
   * which way the app stands (a number of `ActivityInfo`'s screenOrientation; the device's own setting stays), and
   * variables of the core's (`NAME=value`, set for the process). The rate and the way are taken by a later start as well.
   */
  private static final String EXTRA_IMAGE = "image";
  private static final String EXTRA_SILENT = "silent";
  private static final String EXTRA_VIBRATES = "vibrates";
  private static final String EXTRA_RATE = "hz";
  private static final String EXTRA_TURN = "turn";
  private static final String EXTRA_VARIABLES = "env";

  /** The wordmark lies over a page that says nothing no longer than this: it may have something to say in its place. */
  private static final long COVER_MS = 8_000;

  private FrameLayout root;
  private PageHost page;
  private Documents documents;

  /** The device's sound; none where the library did not load. */
  private Speaker speaker;
  private boolean inSight;

  /** Back is the page's ({@link #backIsThePages}). */
  private boolean pageTakesBack;

  private final Runnable back = this::back;

  /** A phone runs: the screen stays on ({@link #screen}). */
  private boolean screenOn;

  private final Runnable screenRests = () -> root.setKeepScreenOn(false);

  private final Runnable uncover = this::uncover;

  /** Android's bars are away, as from the start, unless the page says otherwise ({@link #bars}). */
  private boolean barsAway = true;

  /** When the last pages died, on the clock that only runs forward. */
  private final ArrayDeque<Long> deaths = new ArrayDeque<>();

  @Override
  public void onCreate(Bundle state) {
    super.onCreate(state);
    setVolumeControlStream(AudioManager.STREAM_MUSIC);
    root = new FrameLayout(this);
    root.setOnApplyWindowInsetsListener((v, insets) -> clear(insets));
    setContentView(root);
    if (Build.VERSION.SDK_INT >= 31) Since31.leaveAtOnce(this);
    layBars();
    documents = new Documents(this);
    Core.files = documents;
    Rights.in(this);
    if (Core.devices == null) Core.devices = new Cameras(getApplicationContext());
    if (Core.makes == null) Core.makes = Making.makes(getApplicationContext());
    if (NgfxeApp.broken == null) speaker = new Speaker(this);
    if (debuggable()) {
      WebView.setWebContentsDebuggingEnabled(true);
      asked();
    }
    // a window made again, or opened from the list of the last apps, has the intent of its first start once more
    boolean again = state != null || (getIntent().getFlags() & Intent.FLAG_ACTIVITY_LAUNCHED_FROM_HISTORY) != 0;
    if (!again) shared(getIntent());
  }

  /** What another app opens with this one or shares to it. */
  private void shared(Intent intent) {
    if (NgfxeApp.broken == null) documents.shared(intent);
  }

  /**
   * What the page is kept clear of: Android draws a window under its bars, the camera's hole and the keyboard. With the
   * bars away the page has the whole screen, and the web view tells it where the hole is (`safe-area-inset`): only the
   * keyboard takes of its room. With the bars there it ends at them and at the hole, since a web view tells of bars
   * from version 136 on alone.
   */
  @SuppressWarnings("deprecation")
  private WindowInsets clear(WindowInsets insets) {
    boolean byKind = Build.VERSION.SDK_INT >= 30;
    if (barsAway) {
      int keyboard = byKind
          ? Since30.keyboard(insets)
          : Keyboard.of(insets.getSystemWindowInsetBottom(), navigation());
      root.setPadding(0, 0, 0, keyboard);
      return insets.inset(0, 0, 0, keyboard);
    }
    Insets taken = byKind ? Since30.taken(insets) : insets.getSystemWindowInsets();
    root.setPadding(taken.left, taken.top, taken.right, taken.bottom);
    // what is left, never "consumed": Android then tells the views inside nothing, and the web view would go on keeping
    // the page clear of a hole that lies outside it now
    return insets.inset(taken.left, taken.top, taken.right, taken.bottom);
  }

  /**
   * Below Android 11: the navigation bar's height, there or away. Asked of the window: the insets handed down to a view
   * say nothing of it.
   */
  @SuppressWarnings("deprecation")
  private int navigation() {
    WindowInsets all = root.getRootWindowInsets();
    return all == null ? 0 : all.getStableInsetBottom();
  }

  /** Android's status and navigation bars away (a swipe from the edge brings them back for a moment), or there. */
  @SuppressWarnings("deprecation")
  private void layBars() {
    if (Build.VERSION.SDK_INT >= 30) {
      Since30.lay(getWindow(), barsAway);
    } else {
      int under = View.SYSTEM_UI_FLAG_LAYOUT_STABLE
          | View.SYSTEM_UI_FLAG_LAYOUT_FULLSCREEN
          | View.SYSTEM_UI_FLAG_LAYOUT_HIDE_NAVIGATION;
      int away = View.SYSTEM_UI_FLAG_FULLSCREEN
          | View.SYSTEM_UI_FLAG_HIDE_NAVIGATION
          | View.SYSTEM_UI_FLAG_IMMERSIVE_STICKY;
      getWindow().getDecorView().setSystemUiVisibility(barsAway ? under | away : under);
      // the theme's, for the first picture alone: a window with it is told nothing of the keyboard, which then lies over
      // the page, and has no status bar again
      getWindow().clearFlags(WindowManager.LayoutParams.FLAG_FULLSCREEN);
    }
    root.requestApplyInsets();
  }

  @Override
  public void bars(boolean away) {
    if (away == barsAway) return;
    barsAway = away;
    layBars();
  }

  /** A dialog, the keyboard or another app may have brought the bars back. */
  @Override
  public void onWindowFocusChanged(boolean has) {
    super.onWindowFocusChanged(has);
    if (has) layBars();
  }

  /** What a test asked of the window. */
  private void askedOfWindow() {
    int rate = getIntent().getIntExtra(EXTRA_RATE, 0);
    if (rate > 0) {
      WindowManager.LayoutParams of = getWindow().getAttributes();
      of.preferredRefreshRate = rate;
      getWindow().setAttributes(of);
    }
    if (getIntent().hasExtra(EXTRA_TURN)) {
      setRequestedOrientation(getIntent().getIntExtra(EXTRA_TURN, ActivityInfo.SCREEN_ORIENTATION_UNSPECIFIED));
    }
  }

  /** The switches a test gave with the first start. */
  private void asked() {
    askedOfWindow();
    String[] variables = getIntent().getStringArrayExtra(EXTRA_VARIABLES);
    if (variables == null) return;
    for (String v : variables) {
      int is = v.indexOf('=');
      try {
        if (is > 0) Os.setenv(v.substring(0, is), v.substring(is + 1), true);
      } catch (ErrnoException e) {
        Log.w(NgfxeApp.TAG, v + " was not set: " + e.getMessage());
      }
    }
  }

  @Override
  public void onStart() {
    super.onStart();
    inSight = true;
    Making.inSight(getApplicationContext(), true);
    if (NgfxeApp.broken == null) Core.back();
    if (speaker != null) speaker.start();
    if (page != null) {
      page.web.onResume();
    } else {
      // the first one, one that ended out of sight, or words whose cause may be gone
      root.removeAllViews();
      newPage();
    }
  }

  @Override
  public void onStop() {
    super.onStop();
    inSight = false;
    Making.inSight(getApplicationContext(), false);
    if (speaker != null) speaker.stop();
    if (page != null) page.web.onPause();
    if (NgfxeApp.broken == null && !Core.leave(LEAVE_MS)) {
      Log.w(NgfxeApp.TAG, "not all of the phone was kept within " + LEAVE_MS + " ms");
    }
  }

  @Override
  public void onDestroy() {
    super.onDestroy();
    if (Core.files == documents) Core.files = null;
    Rights.gone(this);
    documents.close();
    root.removeCallbacks(screenRests);
    root.removeCallbacks(uncover);
    if (page != null) page.close();
    page = null;
  }

  /**
   * Whose the next Back is. From Android 13 on the system asks before the press, so that its Back gesture can show the
   * Home screen while it is drawn: the shell takes Back only while the page has something to close. Left alone, Android
   * puts the app away as its Home gesture does.
   */
  @Override
  public void backIsThePages(boolean its) {
    if (its == pageTakesBack) return;
    pageTakesBack = its;
    if (Build.VERSION.SDK_INT >= 33) Since33.back(this, its ? back : null);
  }

  private void back() {
    if (page != null) page.back();
  }

  /** Back up to Android 12, which does not ask before the press. */
  @Override
  @SuppressWarnings("deprecation")
  public void onBackPressed() {
    if (pageTakesBack) back();
    else moveTaskToBack(true);
  }

  /** Android turns the screen off after its usual time again once no phone runs, and with it the app. */
  @Override
  public void screen(boolean on) {
    screenOn = on;
    root.setKeepScreenOn(on);
    root.removeCallbacks(screenRests);
    if (on) root.postDelayed(screenRests, SCREEN_ON_MS);
  }

  /** A touch or a key, anywhere in the app. */
  @Override
  public void onUserInteraction() {
    super.onUserInteraction();
    if (screenOn) screen(true);
  }

  @Override
  public void save(byte[] file) {
    documents.save(file);
  }

  @Override
  public void choose(ValueCallback<Uri[]> field, boolean many, String[] accepts) {
    documents.choose(field, many, accepts);
  }

  @Override
  public void pageGone(boolean crashed) {
    Log.w(NgfxeApp.TAG, crashed ? "the page crashed" : "the system ended the page to free memory");
    page = null;
    backIsThePages(false);
    screen(false);
    long now = SystemClock.elapsedRealtime();
    deaths.add(now);
    while (now - deaths.peek() > DEATHS_WITHIN_MS) deaths.remove();
    // out of sight a new one would only be ended again: it comes with the window
    if (!inSight || isDestroyed()) return;
    if (deaths.size() < DEATHS) {
      newPage();
    } else {
      deaths.clear();
      say("ngfxe's page ended " + DEATHS + " times within a minute. Your phones are kept.", true);
    }
  }

  /**
   * The picture of Android's start screen over the page until the page has drawn its own start, which has the wordmark
   * at the same place: a web view draws an empty page first.
   */
  private void cover() {
    root.setForeground(getDrawable(ofTheme(android.R.attr.windowBackground).resourceId));
    root.postDelayed(uncover, COVER_MS);
  }

  private void uncover() {
    root.removeCallbacks(uncover);
    root.setForeground(null);
    // the ground alone from now on: it shows beside a page that is turned or makes room for the keyboard
    root.setBackgroundColor(ofTheme(android.R.attr.colorBackground).data);
  }

  private TypedValue ofTheme(int attribute) {
    TypedValue v = new TypedValue();
    getTheme().resolveAttribute(attribute, v, true);
    return v;
  }

  @Override
  public void pageDrawn() {
    uncover();
  }

  private void newPage() {
    String no = NgfxeApp.broken != null
        ? "ngfxe cannot run on this device. It needs a 64-bit ARM processor and Android 10 or later."
        : PageHost.lacking();
    if (no == null) {
      try {
        Bridge bridge = new Bridge(getApplicationContext(), image(), !given(EXTRA_SILENT));
        page = new PageHost(this, this, bridge, debuggable() && !given(EXTRA_VIBRATES));
        root.addView(page.web);
        cover();
        return;
      } catch (IOException e) {
        no = "ngfxe's own files do not read. Install it again. (" + e.getMessage() + ")";
      }
    }
    uncover();
    say(no, false);
  }

  /** Words of the shell's own, where no page can be shown; `again`: with a button that loads it once more. */
  private void say(String words, boolean again) {
    Log.e(NgfxeApp.TAG, words);
    LinearLayout all = new LinearLayout(this);
    all.setOrientation(LinearLayout.VERTICAL);
    all.setGravity(Gravity.CENTER);
    TextView t = new TextView(this);
    int around = Math.round(24 * getResources().getDisplayMetrics().density);
    t.setPadding(around, around, around, around);
    t.setTextSize(16);
    t.setGravity(Gravity.CENTER);
    t.setTextIsSelectable(true);
    t.setText(words);
    all.addView(t);
    if (again) {
      Button b = new Button(this);
      b.setText("Open again");
      b.setOnClickListener(
          v -> {
            root.removeView(all);
            newPage();
          });
      all.addView(b, new LinearLayout.LayoutParams(-2, -2));
    }
    root.addView(all);
  }

  private boolean debuggable() {
    return (getApplicationInfo().flags & ApplicationInfo.FLAG_DEBUGGABLE) != 0;
  }

  private boolean given(String extra) {
    return debuggable() && getIntent().getBooleanExtra(extra, false);
  }

  private String image() {
    String i = debuggable() ? getIntent().getStringExtra(EXTRA_IMAGE) : null;
    return i == null ? "" : i;
  }

  /** A volume key is the device's, and says that the person wants to hear. */
  @Override
  public boolean onKeyDown(int code, KeyEvent event) {
    if (speaker != null && (code == KeyEvent.KEYCODE_VOLUME_UP || code == KeyEvent.KEYCODE_VOLUME_DOWN)) {
      speaker.volumeKey();
    }
    return super.onKeyDown(code, event);
  }

  @Override
  public boolean dispatchTouchEvent(MotionEvent event) {
    if (speaker != null && event.getActionMasked() == MotionEvent.ACTION_DOWN) speaker.touched();
    return super.dispatchTouchEvent(event);
  }

  @Override
  protected void onActivityResult(int code, int result, Intent data) {
    super.onActivityResult(code, result, data);
    documents.answered(code, result, data);
  }

  @Override
  public void onRequestPermissionsResult(int code, String[] rights, int[] said) {
    super.onRequestPermissionsResult(code, rights, said);
    Rights.answered(code);
  }

  @Override
  protected void onNewIntent(Intent intent) {
    super.onNewIntent(intent);
    setIntent(intent);
    if (debuggable()) askedOfWindow();
    shared(intent);
  }
}
