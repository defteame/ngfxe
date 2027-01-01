// SPDX-License-Identifier: MPL-2.0
package com.ngfxe;

import android.app.Service;
import android.content.Intent;
import android.os.Binder;
import android.os.IBinder;
import android.os.Parcel;
import android.os.ParcelFileDescriptor;
import android.os.Process;
import android.os.RemoteException;

/**
 * A process that reads one phone's files and nothing else: a flash that breaks the reader, or a reader that never ends,
 * takes this process with it and neither the app nor the Nokia that runs in it. The manifest gives each class here a
 * process of its own, and {@link Helpers} hands each one phone at a time. It is over once the app has no more to ask.
 */
public abstract class FilesService extends Service {
  /** The one thing that is asked of it: the pipe the app asks by, the pipe it answers by; its process's number back. */
  static final int SERVE = IBinder.FIRST_CALL_TRANSACTION;

  /** The reader's stack, bytes: folders are read one in another. */
  private static final long STACK = 8 << 20;

  public static final class A extends FilesService {}

  public static final class B extends FilesService {}

  public static final class C extends FilesService {}

  @Override
  public IBinder onBind(Intent intent) {
    return new Binder() {
      @Override
      protected boolean onTransact(int code, Parcel data, Parcel reply, int flags) throws RemoteException {
        if (code != SERVE) return super.onTransact(code, data, reply, flags);
        ParcelFileDescriptor asks = data.readFileDescriptor();
        ParcelFileDescriptor answers = data.readFileDescriptor();
        reply.writeInt(Process.myPid());
        new Thread(null, () -> serve(asks, answers), "ngfxe-files", STACK).start();
        return true;
      }
    };
  }

  private static void serve(ParcelFileDescriptor asks, ParcelFileDescriptor answers) {
    // without the library nobody answers, and the app sees the pipe's end
    if (NgfxeApp.broken == null) Core.serve(asks.detachFd(), answers.detachFd());
    Process.killProcess(Process.myPid());
  }
}
