// SPDX-License-Identifier: MPL-2.0
package com.ngfxe;

import android.content.ContentResolver;
import android.content.Context;
import android.content.Intent;
import android.content.UriPermission;
import android.database.Cursor;
import android.net.Uri;
import android.os.ParcelFileDescriptor;
import android.provider.DocumentsContract;
import android.provider.DocumentsContract.Document;
import android.provider.OpenableColumns;
import android.system.ErrnoException;
import android.system.Os;
import android.system.OsConstants;
import android.system.StructStatVfs;
import android.webkit.MimeTypeMap;
import java.io.File;
import java.io.FileInputStream;
import java.io.FileNotFoundException;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.util.Locale;
import java.util.Map;
import java.util.concurrent.ConcurrentHashMap;

/**
 * The way out to the person's files. The core writes by path, into a folder of the app's, and the person chose a
 * document or a folder, which is no path: here is which one each path stands for, from the choice until it is written or
 * given up. They are the process's: a window that Android makes anew meanwhile changes nothing.
 */
final class Places {
  private static final String ANY = "application/octet-stream";
  private static final String NO_ROOM = "there is not enough room there";
  private static final String REFUSED = "Android did not take it";

  /** A device with less room than this is full, whatever a place says of its failure, bytes. */
  private static final long FULL = 1 << 20;

  private static final Map<String, Place> PLACES = new ConcurrentHashMap<>();

  /** A document, or a folder of them. */
  private static final class Place {
    final Uri uri;

    /** A document that was there before the person chose it: they said that it may be replaced. */
    final boolean older;

    /** The note that it is not whole; null while it is the person's older one. */
    File note;

    Place(Uri uri, boolean older) {
      this.uri = uri;
      this.older = older;
    }
  }

  private final ContentResolver files;
  private final CutShort cut;
  private final File here;
  private final String path;
  private final Copying copying;

  /** The one folder that was made in the person's, where nothing else was. */
  private Uri alone;

  /** The files that are where the person wants them, and their bytes. */
  private int given;
  private long bytes;

  private Places(Context app, String path) {
    files = app.getContentResolver();
    cut = cut(app);
    here = app.getFilesDir();
    this.path = path;
    copying = new Copying(0, (done, all) -> ask());
  }

  private static CutShort cut(Context app) {
    return new CutShort(new File(app.getFilesDir(), "saving"));
  }

  /** What the core writes at `path` goes to `to`, as the person chose just now. */
  static void put(Context app, String path, Uri to) throws IOException {
    ContentResolver files = app.getContentResolver();
    boolean folder = DocumentsContract.isTreeUri(to);
    Place place = new Place(to, !folder && !empty(files, to));
    // what an ended app leaves cut short can be taken away only with this
    keep(files, to, true);
    if (folder) place.note = cut(app).into(to.toString(), where(files, top(to)));
    else if (!place.older) place.note = cut(app).begin(to.toString(), new File(path).getName());
    PLACES.put(path, place);
  }

  /** Whether the person's place for `path` is known. */
  static boolean has(String path) {
    return PLACES.containsKey(path);
  }

  /**
   * Brings the file `from`, or what is in that folder, to its place, each file out of the app once it is there: where
   * it is, in the person's words. Stopped by the core (Core.given), what came whole into a folder stays there and it is
   * said where; one file alone is not there then (Copying.Stopped).
   */
  static String give(Context app, File from) throws IOException {
    Places p = new Places(app, from.getPath());
    Place to = PLACES.remove(from.getPath());
    try {
      if (to == null) throw new IOException(from.getName() + " has no place.");
      if (!from.isDirectory()) {
        p.file(from, to);
        return where(p.files, to.uri);
      }
      Uri top = top(to.uri);
      try {
        p.folder(from, top, true);
      } catch (Copying.Stopped e) {
        // what is there is whole
      }
      return where(p.files, p.alone == null ? top : p.alone);
    } finally {
      if (to != null) {
        CutShort.end(to.note);
        keep(p.files, to.uri, false);
      }
      Sounds.delete(from);
    }
  }

  /** The folder a tree begins with. */
  private static Uri top(Uri tree) {
    return DocumentsContract.buildDocumentUriUsingTree(tree, DocumentsContract.getTreeDocumentId(tree));
  }

  /** Nothing is written at `path` after all: the empty document that was made for it is taken away again. */
  static void dropped(Context app, String path) {
    Place to = PLACES.remove(path);
    Sounds.delete(new File(path));
    if (to == null) return;
    ContentResolver files = app.getContentResolver();
    if (!to.older && !DocumentsContract.isTreeUri(to.uri)) remove(files, to.uri);
    CutShort.end(to.note);
    keep(files, to.uri, false);
  }

  /** What an app that was ended left cut short is taken away: what is said of it, or null. */
  static String left(Context app) {
    ContentResolver files = app.getContentResolver();
    String said = cut(app).left(
        new CutShort.Documents() {
          @Override
          public boolean delete(String address) {
            return remove(files, Uri.parse(address));
          }

          @Override
          public void deleteEmpty(String folder, String name, long since) {
            removeEmpty(files, Uri.parse(folder), name, since);
          }
        });
    for (UriPermission p : files.getPersistedUriPermissions()) keep(files, p.getUri(), false);
    return said;
  }

  /** Asks the core whether it goes on. */
  private void ask() {
    if (!Core.given(path, given, bytes)) copying.cancel();
  }

  /** The file whole in the document, or no document. An older one stays as it is until the first byte goes there. */
  private void file(File from, Place to) throws IOException {
    boolean begun = !to.older;
    try (InputStream i = new FileInputStream(from)) {
      if (to.older) room(to.uri, from.length());
      else if (to.note == null) to.note = cut.begin(to.uri.toString(), from.getName());
      // "wt": with "w" alone a longer file keeps its end since Android 10
      try (OutputStream o = files.openOutputStream(to.uri, "wt")) {
        if (o == null) throw new IOException("it cannot be written there");
        begun = true;
        if (to.older) to.note = cut.begin(to.uri.toString(), from.getName());
        copying.copy(i, o);
      }
    } catch (IOException | RuntimeException e) {
      boolean gone = !begun || remove(files, to.uri);
      boolean older = to.older && begun;
      if (e instanceof Copying.Stopped && gone && !older) throw (Copying.Stopped) e;
      throw new IOException(CutShort.words(from.getName(), why(e), older, gone), e);
    } finally {
      CutShort.end(to.note);
    }
    given++;
    bytes += from.length();
    Sounds.delete(from);
  }

  /** Throws where the older document `at` can't be replaced by `length` bytes for want of room, which not every place
   * says: what is there is better than neither. */
  private void room(Uri at, long length) throws IOException {
    try (ParcelFileDescriptor d = files.openFileDescriptor(at, "r")) {
      if (d == null) return;
      StructStatVfs there = Os.fstatvfs(d.getFileDescriptor());
      long free = there.f_bavail * there.f_frsize + Math.max(d.getStatSize(), 0);
      if (there.f_blocks > 0 && free < length) throw new IOException(NO_ROOM);
    } catch (ErrnoException | SecurityException | FileNotFoundException e) {
      // it does not say
    }
  }

  /** Whether `e` says that the device filled up under what was written. */
  static boolean full(Exception e) {
    return e.getCause() instanceof ErrnoException && ((ErrnoException) e.getCause()).errno == OsConstants.ENOSPC;
  }

  private String why(Exception e) {
    if (e instanceof Copying.Stopped) return "it was stopped";
    if (full(e) || here.getUsableSpace() < FULL) return NO_ROOM;
    // such a one names a path, which is no word for a person
    return e.getMessage() == null || e instanceof FileNotFoundException ? REFUSED : e.getMessage();
  }

  /** What is in `from` into the folder `to`, the person's own where `top`. */
  private void folder(File from, Uri to, boolean top) throws IOException {
    File[] all = from.listFiles();
    if (all == null) throw new IOException(from.getName() + " cannot be read.");
    for (File one : all) {
      ask();
      if (copying.cancelled()) throw new Copying.Stopped();
      boolean folder = one.isDirectory();
      Place at = made(to, folder ? Document.MIME_TYPE_DIR : type(one.getName()), one.getName());
      if (folder && top && all.length == 1) alone = at.uri;
      if (folder) folder(one, at.uri, false);
      else file(one, at);
    }
    ask();
  }

  /** A new document in the folder `in`, or a folder. There is a note of a document from before it is made. */
  private Place made(Uri in, String type, String name) throws IOException {
    boolean folder = Document.MIME_TYPE_DIR.equals(type);
    File next = null;
    Uri at = null;
    try {
      if (!folder) next = cut.next(in.toString(), name);
      at = DocumentsContract.createDocument(files, in, type, name);
      if (at == null) throw new IOException(REFUSED);
      Place place = new Place(at, false);
      if (!folder) place.note = cut.begin(at.toString(), name);
      return place;
    } catch (IOException | RuntimeException e) {
      if (at != null) remove(files, at);
      boolean full = here.getUsableSpace() < FULL;
      throw new IOException(CutShort.words(name, full ? NO_ROOM : REFUSED, false, true), e);
    } finally {
      CutShort.end(next);
    }
  }

  /** What was made under `name` in `folder` since then and is empty is taken away. Android may have put a number to the
   * name. */
  private static void removeEmpty(ContentResolver files, Uri folder, String name, long since) {
    String stem = name.contains(".") ? name.substring(0, name.lastIndexOf('.')) : name;
    Uri inside = DocumentsContract.buildChildDocumentsUriUsingTree(folder, DocumentsContract.getDocumentId(folder));
    String[] columns = {
      Document.COLUMN_DOCUMENT_ID, Document.COLUMN_DISPLAY_NAME, Document.COLUMN_MIME_TYPE, Document.COLUMN_SIZE,
      Document.COLUMN_LAST_MODIFIED
    };
    try (Cursor c = files.query(inside, columns, null, null, null)) {
      while (c != null && c.moveToNext()) {
        boolean its = c.getString(1) != null && c.getString(1).startsWith(stem) && !c.isNull(3) && c.getLong(3) == 0;
        // storage may keep its times in whole seconds, or every other one
        if (!its || Document.MIME_TYPE_DIR.equals(c.getString(2)) || c.getLong(4) < since - 2000) continue;
        remove(files, DocumentsContract.buildDocumentUriUsingTree(folder, c.getString(0)));
      }
    } catch (RuntimeException e) {
      // the folder is gone, or its app gives it no more
    }
  }

  /** Whether the document is gone now. */
  private static boolean remove(ContentResolver files, Uri document) {
    try {
      return DocumentsContract.deleteDocument(files, document);
    } catch (IOException | RuntimeException e) {
      return false;
    }
  }

  /** The right to a place, kept over the app's end while something is written there. */
  private static void keep(ContentResolver files, Uri to, boolean on) {
    int rights = Intent.FLAG_GRANT_READ_URI_PERMISSION | Intent.FLAG_GRANT_WRITE_URI_PERMISSION;
    try {
      if (on) files.takePersistableUriPermission(to, rights);
      else files.releasePersistableUriPermission(to, rights);
    } catch (SecurityException e) {
      // not every app that has documents gives it: then a file cut short is told of, and stays
    }
  }

  /** Whether the document is known to hold nothing. */
  private static boolean empty(ContentResolver files, Uri document) {
    try (Cursor c = files.query(document, new String[] {OpenableColumns.SIZE}, null, null, null)) {
      return c != null && c.moveToFirst() && !c.isNull(0) && c.getLong(0) == 0;
    } catch (RuntimeException e) {
      return false;
    }
  }

  /** The document's place in the person's words: its path in the device's storage where it has one, else its name. */
  private static String where(ContentResolver files, Uri u) {
    if ("com.android.externalstorage.documents".equals(u.getAuthority())) {
      String path = FileNames.place(DocumentsContract.getDocumentId(u));
      if (!path.isEmpty()) return path;
    }
    try (Cursor c = files.query(u, new String[] {OpenableColumns.DISPLAY_NAME}, null, null, null)) {
      if (c != null && c.moveToFirst() && c.getString(0) != null) {
        return "com.android.providers.downloads.documents".equals(u.getAuthority())
            ? FileNames.download(DocumentsContract.getDocumentId(u), c.getString(0))
            : c.getString(0);
      }
    }
    return "file";
  }

  /** What a file of this name holds, as Android has it. */
  static String type(String name) {
    String its = MimeTypeMap.getSingleton()
        .getMimeTypeFromExtension(name.substring(name.lastIndexOf('.') + 1).toLowerCase(Locale.ROOT));
    return its == null ? ANY : its;
  }
}
