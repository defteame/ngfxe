// SPDX-License-Identifier: MPL-2.0
package com.ngfxe;

import java.io.File;
import java.util.ArrayList;
import java.util.List;

/** The names other apps give their documents, as names of files of ours. */
final class FileNames {
  private static final int MAX = 120;

  private FileNames() {}

  /** `name` in `folder`, or with a number where it is taken. */
  static File free(File folder, String name) {
    File at = new File(folder, name);
    int dot = name.lastIndexOf('.') > 0 ? name.lastIndexOf('.') : name.length();
    for (int n = 2; at.exists(); n++) {
      at = new File(folder, name.substring(0, dot) + " (" + n + ")" + name.substring(dot));
    }
    return at;
  }

  /** A name another app gave, as one of ours: no path, no control character, not hidden, not too long. */
  static String clean(String given) {
    String name = given.substring(Math.max(given.lastIndexOf('/'), given.lastIndexOf('\\')) + 1);
    name = name.replaceAll("[\\p{Cntrl}:*?\"<>|]", "_").replaceFirst("^[. ]+", "");
    if (name.length() > MAX) {
      int dot = name.lastIndexOf('.');
      String end = dot > 0 && name.length() - dot <= 12 ? name.substring(dot) : "";
      name = name.substring(0, MAX - end.length()) + end;
    }
    return name.isEmpty() ? "file" : name;
  }

  /**
   * Where a document of the device's own storage lies, as the person knows it, by the id Android gives it; empty for the
   * storage itself. Android 10 names what is in Documents by that folder ("home:a"), later ones by its path
   * ("primary:Documents/a").
   */
  static String place(String id) {
    String path = id.substring(id.indexOf(':') + 1);
    if (!id.startsWith("home:")) return path;
    return path.isEmpty() ? "Documents" : "Documents/" + path;
  }

  /** Where a document of Android's downloads lies, whose id says nothing of it: its name in their folder. */
  static String download(String id, String name) {
    return "downloads".equals(id) ? "Download" : "Download/" + name;
  }

  /**
   * The types a picker shows alone, from what a field of the page's takes (an `accept`'s parts): pictures, sounds and
   * films, which Android knows. None, and so every file, for anything else: it would be greyed out.
   */
  static String[] media(String[] accepts) {
    List<String> types = new ArrayList<>();
    for (String a : accepts) {
      if (a.matches("(image|audio|video)/.+")) types.add(a);
      // an end beside them is one of theirs (".png,image/png"); another type isn't
      else if (!a.startsWith(".")) return new String[0];
    }
    return types.toArray(new String[0]);
  }
}
