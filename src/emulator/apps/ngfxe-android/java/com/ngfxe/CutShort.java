// SPDX-License-Identifier: MPL-2.0
package com.ngfxe;

import java.io.File;
import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;

/**
 * A file that is not whole must not stand under its name as if it were. While one is on its way to the person's place, a
 * note says which: if the app is ended meanwhile, its next start finds the note, takes the file away and says so.
 */
final class CutShort {
  /** The person's documents, by their addresses. */
  interface Documents {
    /** Whether the document is gone now. */
    boolean delete(String address);
  }

  private final File notes;

  CutShort(File notes) {
    this.notes = notes;
  }

  /** From here on the document at `address`, of this name, is not whole: the note of it, for end(). */
  synchronized File begin(String address, String name) throws IOException {
    if (!notes.isDirectory() && !notes.mkdirs()) throw new IOException("There is no room on this device.");
    File note = FileNames.free(notes, "file");
    Files.write(note.toPath(), (address + "\n" + name).getBytes(StandardCharsets.UTF_8));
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
    String names = "";
    boolean gone = true;
    for (File note : all) {
      try {
        String[] was = new String(Files.readAllBytes(note.toPath()), StandardCharsets.UTF_8).split("\n", 2);
        // a note cut short itself: nothing was written yet
        if (was.length < 2) continue;
        gone &= documents.delete(was[0]);
        names += (names.isEmpty() ? "" : ", ") + was[1];
      } catch (IOException e) {
        // a note that cannot be read names no file
      } finally {
        end(note);
      }
    }
    if (names.isEmpty()) return null;
    return "ngfxe was ended while it saved " + names + ". " + (gone ? "" : "What is there is not complete. ")
        + "Save it again.";
  }

  /** Why `name` was not saved, and what that left: `older`: it was to take the place of a file the person had, and had
   * begun to; `gone`: no part of it is there. */
  static String words(String name, String why, boolean older, boolean gone) {
    String words = name + " was not saved: " + why + ".";
    if (!gone) return words + " What is there of it is not complete.";
    return older ? words + " The older file of that name is gone." : words;
  }
}
