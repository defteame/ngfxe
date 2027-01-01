// SPDX-License-Identifier: MPL-2.0
package com.ngfxe;

import java.io.File;
import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.util.Collection;
import java.util.TreeSet;

/**
 * A file that is not whole must not stand under its name as if it were. While one is on its way to the person's place,
 * a note says which: if the app is ended meanwhile, its next start finds the note, takes the file away and says so. A
 * save of many into a folder has a note of its own, since some of them may not have been begun.
 */
final class CutShort {
  /** The person's documents, by their addresses. */
  interface Documents {
    /** Whether the document is gone now. */
    boolean delete(String address);

    /** Takes away what was made under `name` in the folder since then (ms of the epoch) and has nothing in it. */
    void deleteEmpty(String folder, String name, long since);
  }

  private static final String FILE = "file";
  private static final String NEXT = "next";
  private static final String FOLDER = "folder";

  private final File notes;

  CutShort(File notes) {
    this.notes = notes;
  }

  /** From here on the document at `address`, of this name, is not whole: the note of it, for end(). */
  File begin(String address, String name) throws IOException {
    return note(FILE, address, name);
  }

  /** A document of this name is about to be made in the folder at `address`: where it will be nobody knows yet. */
  File next(String address, String name) throws IOException {
    return note(NEXT, address, name);
  }

  /** From here on files are on their way into the folder at `address`, which the person knows by `name`. */
  File into(String address, String name) throws IOException {
    return note(FOLDER, address, name);
  }

  private synchronized File note(String what, String address, String name) throws IOException {
    if (!notes.isDirectory() && !notes.mkdirs()) throw new IOException("There is no room on this device.");
    File note = FileNames.free(notes, "file");
    Files.write(note.toPath(), (what + "\n" + address + "\n" + name).getBytes(StandardCharsets.UTF_8));
    return note;
  }

  /** It is whole, or taken away. */
  static void end(File note) {
    if (note != null) note.delete();
  }

  /** What an ended app left is taken away: what is said of it, null where there is nothing. */
  synchronized String left(Documents documents) {
    File[] all = notes.listFiles();
    if (all == null) return null;
    Collection<String> names = new TreeSet<>();
    Collection<String> folders = new TreeSet<>();
    Collection<String> stay = new TreeSet<>();
    for (File note : all) {
      try {
        String[] was = new String(Files.readAllBytes(note.toPath()), StandardCharsets.UTF_8).split("\n", 3);
        // a note cut short itself: nothing was written yet
        if (was.length < 3) continue;
        if (was[0].equals(FOLDER)) {
          folders.add(was[2]);
        } else if (was[0].equals(NEXT)) {
          documents.deleteEmpty(was[1], was[2], note.lastModified());
        } else {
          names.add(was[2]);
          if (!documents.delete(was[1])) stay.add(was[2]);
        }
      } catch (IOException e) {
        // a note that cannot be read names no file
      } finally {
        end(note);
      }
    }
    String part = stay.isEmpty() ? "" : "What is there of " + String.join(", ", stay) + " is not complete. ";
    if (!folders.isEmpty()) {
      return "ngfxe was ended while it saved files to " + String.join(", ", folders) + ". " + part
          + "Not all of them are there. Save them again.";
    }
    if (names.isEmpty()) return null;
    return "ngfxe was ended while it saved " + String.join(", ", names) + ". " + part + "Save it again.";
  }

  /** Why `name` was not saved, and what that left: `older`: it was to take the place of a file the person had, and had
   * begun to; `gone`: no part of it is there. */
  static String words(String name, String why, boolean older, boolean gone) {
    String words = name + " was not saved: " + why + ".";
    if (!gone) return words + " What is there of it is not complete.";
    return older ? words + " The older file of that name is gone." : words;
  }
}
