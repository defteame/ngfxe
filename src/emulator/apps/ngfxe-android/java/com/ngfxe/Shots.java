// SPDX-License-Identifier: MPL-2.0
package com.ngfxe;

import android.content.ContentResolver;
import android.content.ContentValues;
import android.content.Context;
import android.net.Uri;
import android.os.Environment;
import android.provider.MediaStore;
import java.io.IOException;
import java.io.OutputStream;

/** A phone's screenshots among the device's pictures, where its gallery shows them. The app's own files there need no
 * right. */
final class Shots {
  private static final String FOLDER = Environment.DIRECTORY_PICTURES + "/ngfxe";

  private Shots() {}

  /** Puts a picture there, whole or not at all: where it is, in the person's words. Not for the main thread. */
  static String keep(Context app, String name, byte[] png) throws IOException {
    ContentResolver files = app.getContentResolver();
    ContentValues v = new ContentValues();
    v.put(MediaStore.Images.Media.DISPLAY_NAME, name);
    v.put(MediaStore.Images.Media.MIME_TYPE, "image/png");
    v.put(MediaStore.Images.Media.RELATIVE_PATH, FOLDER);
    v.put(MediaStore.Images.Media.IS_PENDING, 1);
    Uri at = files.insert(MediaStore.Images.Media.getContentUri(MediaStore.VOLUME_EXTERNAL_PRIMARY), v);
    if (at == null) throw new IOException("the device's pictures take no file");
    try (OutputStream o = files.openOutputStream(at)) {
      if (o == null) throw new IOException("the device's pictures take no file");
      o.write(png);
    } catch (IOException | RuntimeException e) {
      files.delete(at, null, null);
      throw e;
    }
    v.clear();
    v.put(MediaStore.Images.Media.IS_PENDING, 0);
    files.update(at, v, null, null);
    return FOLDER + "/" + name;
  }
}
