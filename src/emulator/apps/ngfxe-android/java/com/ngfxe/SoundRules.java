// SPDX-License-Identifier: MPL-2.0
package com.ngfxe;

/**
 * When the Nokia is heard beside the device's other sounds. It knows nothing of Android: {@link Speaker} tells it what
 * happens and does what it says.
 *
 * <p>The Nokia takes the sound (other programs' music goes down) while it makes a sound, and gives it back some seconds
 * after. A call or an alarm hushes it until that is over; a program that takes the sound for good hushes it until the
 * person touches the Nokia. A device on silent, and headphones pulled out, hush it until the person turns the volume,
 * who is told so once the Nokia makes a sound. Hushed, it goes on all the same.
 */
final class SoundRules {
  /** How long after its last sound the Nokia gives the device's sound back, ms. */
  static final long QUIET_MS = 5000;

  /** How often a sound that was refused is asked for again, ms. */
  static final long AGAIN_MS = 1000;

  /** Android's way to the sound. */
  interface Device {
    /** Asks for the sound: whether it was given. */
    boolean take();

    void giveBack();

    void hush(boolean on);

    /** Tells the person. */
    void say(String words);
  }

  private final Device device;
  private boolean ours;
  private boolean refused;

  /** Another program has it for a while, or for good. */
  private boolean lent;
  private boolean gone;

  /** Silent mode, or headphones pulled out, and no volume key since. */
  private boolean silenced;

  /** Why, until the person was told. */
  private String unsaid;
  private boolean calling;
  private boolean hushed;
  private long loudAt;
  private long askedAt;

  SoundRules(Device device) {
    this.device = device;
  }

  /** Several times a second while the app is in sight: whether the Nokia sounds, and whether the device is in a call. */
  void look(long now, boolean loud, boolean call) {
    calling = call;
    if (loud) {
      loudAt = now;
      if (unsaid != null) device.say(unsaid);
      unsaid = null;
      boolean asks = !ours && !gone && !silenced && !calling && (!refused || now - askedAt >= AGAIN_MS);
      if (asks) {
        askedAt = now;
        ours = device.take();
        refused = !ours;
      }
    } else if (now - loudAt >= QUIET_MS) {
      letGo();
      refused = false;
    }
    tell();
  }

  /** Another program took the sound: for a while, or for good. */
  void lost(boolean forGood) {
    if (!ours) return;
    lent = !forGood;
    if (forGood) {
      ours = false;
      gone = true;
    }
    tell();
  }

  /** It is ours again. */
  void given() {
    lent = false;
    tell();
  }

  /** The device is on silent, or its headphones are gone. {@code why}: what the person is told once a sound is missed. */
  void silence(String why) {
    if (!silenced) unsaid = why;
    silenced = true;
    letGo();
    tell();
  }

  /** The person turned the volume: they want to hear it. */
  void volume() {
    silenced = false;
    unsaid = null;
    touched();
  }

  /** The person touched the Nokia. */
  void touched() {
    gone = false;
    tell();
  }

  /** The app goes out of sight, and the Nokia stops. */
  void leave() {
    letGo();
    refused = false;
    gone = false;
    tell();
  }

  private void letGo() {
    if (ours) device.giveBack();
    ours = false;
    lent = false;
  }

  private void tell() {
    boolean on = lent || gone || refused || silenced || calling;
    if (on == hushed) return;
    hushed = on;
    device.hush(on);
  }
}
