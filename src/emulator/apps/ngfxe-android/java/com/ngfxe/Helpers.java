// SPDX-License-Identifier: MPL-2.0
package com.ngfxe;

import android.content.ComponentName;
import android.content.Context;
import android.content.Intent;
import android.content.ServiceConnection;
import android.os.IBinder;
import android.os.Parcel;
import android.os.ParcelFileDescriptor;
import android.os.Process;
import android.os.RemoteException;
import android.util.Log;
import java.io.IOException;
import java.util.ArrayDeque;
import java.util.HashMap;
import java.util.Map;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;

/**
 * The files helpers the core starts and ends (src/helper.rs), each in a process of {@link FilesService}'s. There are as
 * many at once as there are such processes; one more waits until one is free. Everything here is its one thread's.
 */
final class Helpers {
  private static final Class<?>[] PROCESSES = {FilesService.A.class, FilesService.B.class, FilesService.C.class};

  private static final ExecutorService ONE =
      Executors.newSingleThreadExecutor(r -> new Thread(r, "ngfxe-helpers"));

  /** Who has each process, until that process is dead. */
  private static final Helper[] HAS = new Helper[PROCESSES.length];

  private static final ArrayDeque<Helper> WAIT = new ArrayDeque<>();

  /** Every helper that is not over, by the core's number. */
  private static final Map<Integer, Helper> ALL = new HashMap<>();

  private Helpers() {}

  /** A helper for the core: the ends of its two pipes are the helper's, and closed here in any case. */
  static void start(Context app, int number, int asks, int answers) {
    Helper h = new Helper(app, number, ParcelFileDescriptor.adoptFd(asks), ParcelFileDescriptor.adoptFd(answers));
    ONE.execute(
        () -> {
          ALL.put(number, h);
          WAIT.add(h);
          next();
        });
  }

  /** The core needs it no more. */
  static void over(int number) {
    ONE.execute(
        () -> {
          Helper h = ALL.get(number);
          if (h != null) h.over();
        });
  }

  private static void next() {
    for (int i = 0; i < HAS.length && !WAIT.isEmpty(); i++) {
      if (HAS[i] != null) continue;
      HAS[i] = WAIT.remove();
      HAS[i].bind(i);
    }
  }

  private static final class Helper implements ServiceConnection {
    private final Context app;
    private final int number;

    /** The pipes' ends, until the process has them. */
    private ParcelFileDescriptor asks;
    private ParcelFileDescriptor answers;

    private int at = -1;
    private boolean bound;

    /** Its process, once that serves; 0 before. */
    private int process;

    Helper(Context app, int number, ParcelFileDescriptor asks, ParcelFileDescriptor answers) {
      this.app = app;
      this.number = number;
      this.asks = asks;
      this.answers = answers;
    }

    void bind(int place) {
      at = place;
      // in sight of the person's own apps it is the first of ours that may go, and never one that Android freezes
      int how = Context.BIND_AUTO_CREATE | Context.BIND_NOT_PERCEPTIBLE;
      bound = true;
      if (!app.bindService(new Intent(app, PROCESSES[place]), how, ONE, this)) over();
    }

    @Override
    public void onServiceConnected(ComponentName name, IBinder service) {
      if (asks == null) return;
      Parcel data = Parcel.obtain();
      Parcel reply = Parcel.obtain();
      try {
        service.linkToDeath(() -> ONE.execute(this::dead), 0);
        data.writeFileDescriptor(asks.getFileDescriptor());
        data.writeFileDescriptor(answers.getFileDescriptor());
        service.transact(FilesService.SERVE, data, reply, 0);
        process = reply.readInt();
        close();
      } catch (RemoteException e) {
        // the process died first: Android starts another and connects it
        Log.w(NgfxeApp.TAG, "a files helper's process was gone at once");
      } finally {
        data.recycle();
        reply.recycle();
      }
    }

    @Override
    public void onServiceDisconnected(ComponentName name) {
      if (asks == null) over();
    }

    @Override
    public void onBindingDied(ComponentName name) {
      over();
    }

    @Override
    public void onNullBinding(ComponentName name) {
      over();
    }

    /** Its process ended where it still runs; the place is free once that is dead. */
    void over() {
      if (ALL.remove(number) == null) return;
      WAIT.remove(this);
      close();
      if (bound) app.unbindService(this);
      if (process != 0) Process.killProcess(process);
      else free();
    }

    /** Its process is dead. */
    private void dead() {
      if (process == 0) return;
      over();
      free();
    }

    private void free() {
      if (at < 0 || HAS[at] != this) return;
      HAS[at] = null;
      next();
    }

    /** With the last of the ends closed, the core sees the pipe's end. */
    private void close() {
      for (ParcelFileDescriptor p : new ParcelFileDescriptor[] {asks, answers}) {
        try {
          if (p != null) p.close();
        } catch (IOException e) {
          Log.w(NgfxeApp.TAG, "a pipe did not close: " + e.getMessage());
        }
      }
      asks = null;
      answers = null;
    }
  }
}
