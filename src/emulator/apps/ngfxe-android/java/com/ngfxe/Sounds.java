// SPDX-License-Identifier: MPL-2.0
package com.ngfxe;

import android.content.Context;
import android.content.pm.PackageInfo;
import android.content.pm.PackageManager;
import android.content.res.AssetManager;
import java.io.File;
import java.io.FileOutputStream;
import java.io.IOException;
import java.io.InputStream;

/**
 * The built-in sounds as files: the core reads files, and a phone without its sounds runs otherwise. Unpacked once for
 * each installed version, whole or not at all.
 */
final class Sounds {
  /** Where they are in the app: the page's own copy, one set for both cores. */
  private static final String FROM = "web/app/sounds";

  private Sounds() {}

  /** This version's folder of sounds, unpacked where it is not there yet. Not for the main thread. */
  static File folder(Context app) throws IOException {
    File all = new File(app.getNoBackupFilesDir(), "program");
    File mine = new File(all, version(app));
    File sounds = new File(mine, "sounds");
    if (sounds.isDirectory()) return sounds;
    // an earlier version's, and one that was not finished
    delete(all);
    File part = new File(mine, "sounds.part");
    copy(app.getAssets(), FROM, part);
    if (!part.renameTo(sounds)) throw new IOException("cannot rename " + part);
    return sounds;
  }

  /** The installed version: a build installed over itself has another time. */
  private static String version(Context app) {
    try {
      PackageInfo p = app.getPackageManager().getPackageInfo(app.getPackageName(), 0);
      return p.getLongVersionCode() + "-" + p.lastUpdateTime;
    } catch (PackageManager.NameNotFoundException e) {
      throw new IllegalStateException(e);
    }
  }

  /** An asset folder's files and folders into `to`: a folder is what lists something. */
  private static void copy(AssetManager assets, String from, File to) throws IOException {
    if (!to.isDirectory() && !to.mkdirs()) throw new IOException("cannot make " + to);
    byte[] buffer = new byte[1 << 16];
    for (String name : assets.list(from)) {
      String asset = from + "/" + name;
      File file = new File(to, name);
      if (assets.list(asset).length > 0) {
        copy(assets, asset, file);
        continue;
      }
      try (InputStream in = assets.open(asset);
          FileOutputStream out = new FileOutputStream(file)) {
        for (int n; (n = in.read(buffer)) > 0; ) out.write(buffer, 0, n);
        out.getFD().sync();
      }
    }
  }

  /** A file, or a folder with all it holds. */
  static void delete(File f) {
    File[] in = f.listFiles();
    if (in != null) for (File one : in) delete(one);
    f.delete();
  }
}
