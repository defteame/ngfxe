// SPDX-License-Identifier: MPL-2.0
package com.ngfxe;

import java.io.File;
import java.io.FileNotFoundException;
import java.io.IOException;

/** The names the files under one folder have for other apps: their paths from it, and never a way out of it. */
final class Inside {
  /** The folder itself. */
  static final String TOP = ".";

  private Inside() {}

  /** Whether `file` is `top` or lies under it, by its path. */
  static boolean under(File top, File file) {
    return file.equals(top) || file.getPath().startsWith(top.getPath() + File.separator);
  }

  /** The name of `file`, which lies under `top`. */
  static String id(File top, File file) {
    if (file.equals(top)) return TOP;
    return file.getPath().substring(top.getPath().length() + 1).replace(File.separatorChar, '/');
  }

  /** The file of this name; a name that leads out of the folder has none. */
  static File file(File top, String id) throws FileNotFoundException {
    File f = id.equals(TOP) ? top : new File(top, id);
    try {
      // as it is written and as it is on the disk: no `..`, and no link that leads elsewhere
      File real = f.getCanonicalFile();
      File from = top.getCanonicalFile();
      if (under(from, real) && id(from, real).equals(id) && f.exists()) return f;
    } catch (IOException e) {
      // no such file
    }
    throw new FileNotFoundException(id);
  }

  /** Whether the folder `parent` holds `id`, at any depth. */
  static boolean holds(String parent, String id) {
    return parent.equals(TOP) ? !id.equals(TOP) : id.startsWith(parent + "/");
  }
}
