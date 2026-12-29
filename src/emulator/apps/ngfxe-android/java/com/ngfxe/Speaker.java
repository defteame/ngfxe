// SPDX-License-Identifier: MPL-2.0
package com.ngfxe;

import android.app.Activity;
import android.content.BroadcastReceiver;
import android.content.Context;
import android.content.Intent;
import android.content.IntentFilter;
import android.media.AudioAttributes;
import android.media.AudioDeviceInfo;
import android.media.AudioFocusRequest;
import android.media.AudioManager;
import android.os.Handler;
import android.os.Looper;
import android.os.SystemClock;
import android.widget.Toast;

/** The device's sound, for {@link SoundRules}: what Android says of it, while the app is in sight. */
final class Speaker implements SoundRules.Device {
  private static final long LOOK_MS = 200;

  private final Activity window;
  private final AudioManager audio;
  private final Handler main = new Handler(Looper.getMainLooper());
  private final SoundRules rules = new SoundRules(this);
  private final AudioFocusRequest ask;
  private final Runnable look = this::look;

  /** The device was on silent when the app was last looked at. */
  private boolean onSilent;

  private final BroadcastReceiver unplugged = new BroadcastReceiver() {
    @Override
    public void onReceive(Context context, Intent intent) {
      if (rules.silence()) say("Headphones disconnected: the phone is muted. Press a volume key to hear it.");
    }
  };

  Speaker(Activity window) {
    this.window = window;
    audio = window.getSystemService(AudioManager.class);
    ask = new AudioFocusRequest.Builder(AudioManager.AUDIOFOCUS_GAIN_TRANSIENT_MAY_DUCK)
        .setAudioAttributes(new AudioAttributes.Builder()
            .setUsage(AudioAttributes.USAGE_MEDIA)
            .setContentType(AudioAttributes.CONTENT_TYPE_MUSIC)
            .build())
        // a Nokia turned down under another sound would be heard in pieces: it is hushed instead
        .setWillPauseWhenDucked(true)
        .setOnAudioFocusChangeListener(this::changed, main)
        .build();
  }

  private void changed(int how) {
    if (how == AudioManager.AUDIOFOCUS_GAIN) rules.given();
    else rules.lost(how == AudioManager.AUDIOFOCUS_LOSS);
  }

  /** The app is in sight. */
  void start() {
    window.registerReceiver(unplugged, new IntentFilter(AudioManager.ACTION_AUDIO_BECOMING_NOISY));
    look.run();
  }

  /** The app is out of sight. */
  void stop() {
    main.removeCallbacks(look);
    window.unregisterReceiver(unplugged);
    rules.leave();
  }

  private void look() {
    boolean silent = audio.getRingerMode() != AudioManager.RINGER_MODE_NORMAL && !headphones();
    if (silent && !onSilent && rules.silence()) {
      say("This device is on silent, so the phone is muted. Press a volume key to hear it.");
    }
    onSilent = silent;
    rules.look(SystemClock.elapsedRealtime(), Core.sounding(), audio.getMode() != AudioManager.MODE_NORMAL);
    main.postDelayed(look, LOOK_MS);
  }

  private boolean headphones() {
    for (AudioDeviceInfo d : audio.getDevices(AudioManager.GET_DEVICES_OUTPUTS)) {
      switch (d.getType()) {
        case AudioDeviceInfo.TYPE_WIRED_HEADPHONES:
        case AudioDeviceInfo.TYPE_WIRED_HEADSET:
        case AudioDeviceInfo.TYPE_BLUETOOTH_A2DP:
        case AudioDeviceInfo.TYPE_USB_HEADSET:
        case 26: // TYPE_BLE_HEADSET, named from Android 12 on
          return true;
        default:
      }
    }
    return false;
  }

  void volumeKey() {
    rules.volume();
  }

  void touched() {
    rules.touched();
  }

  @Override
  public boolean take() {
    return audio.requestAudioFocus(ask) == AudioManager.AUDIOFOCUS_REQUEST_GRANTED;
  }

  @Override
  public void giveBack() {
    audio.abandonAudioFocusRequest(ask);
  }

  @Override
  public void hush(boolean on) {
    Core.hush(on);
  }

  private void say(String words) {
    Toast.makeText(window, words, Toast.LENGTH_LONG).show();
  }
}
