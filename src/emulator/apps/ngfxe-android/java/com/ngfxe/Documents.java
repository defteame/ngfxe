// SPDX-License-Identifier: MPL-2.0
package com.ngfxe;

import android.app.Activity;
import android.content.ActivityNotFoundException;
import android.content.ContentResolver;
import android.content.Intent;
import android.database.Cursor;
import android.net.Uri;
import android.os.Handler;
import android.os.Looper;
import android.provider.DocumentsContract;
import android.provider.DocumentsContract.Document;
import android.provider.OpenableColumns;
import android.webkit.MimeTypeMap;
import android.widget.Toast;
import java.io.File;
import java.io.FileInputStream;
import java.io.FileOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.List;
import java.util.Locale;
import java.util.Map;
import java.util.concurrent.CompletableFuture;
import java.util.concurrent.ConcurrentHashMap;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;

/**
 * The core's file dialogs, by Android's own pickers. The core reads and writes by path, and what a person picks here is
 * no path: a picked document is copied into the app's cache first, and what the core writes for the person goes there
 * before it goes into the document they chose. The app asks for no right to the device's files.
 */
final class Documents implements Core.Files {
  /** The first request code of ours; a question's number is added to it. */
  private static final int CODE = 0x4000;

  /** Room that is left free on the device beside what is copied, bytes. */
  private static final long SPARE = 64L << 20;

  private static final String ANY = "application/octet-stream";

  /** One after the other, and never on the main thread. */
  private static final ExecutorService COPIER =
      Executors.newSingleThreadExecutor(r -> new Thread(r, "ngfxe-files"));

  /** The process has cleared what an earlier one left in the cache. */
  private static boolean cleared;

  private final Activity window;
  private final File in;
  private final File out;
  private final Handler main = new Handler(Looper.getMainLooper());

  /** The questions whose pickers are open, each with what it asks for; the main thread's. */
  private final Map<Integer, Question> open = new HashMap<>();

  /** Where what the core writes at a path goes: a document, or a folder of them. */
  private final Map<String, Uri> places = new ConcurrentHashMap<>();

  /** The last number of a question of the shell's own; the core's count up from 1. */
  private int own;

  private static final class Question {
    final String what;
    final String name;

    /** Who waits for the place, where the shell itself asked. */
    final CompletableFuture<Uri> place;

    Question(String what, String name, CompletableFuture<Uri> place) {
      this.what = what;
      this.name = name;
      this.place = place;
    }
  }

  Documents(Activity window) {
    this.window = window;
    File all = new File(window.getCacheDir(), "documents");
    in = new File(all, "in");
    out = new File(all, "out");
    if (!cleared) Sounds.delete(all);
    cleared = true;
  }

  @Override
  public void ask(int id, String what, String name) {
    main.post(() -> show(id, new Question(what, name, null)));
  }

  private void show(int id, Question q) {
    Intent i;
    switch (q.what) {
      case "save":
        i = new Intent(Intent.ACTION_CREATE_DOCUMENT)
            .addCategory(Intent.CATEGORY_OPENABLE)
            .setType(type(q.name))
            .putExtra(Intent.EXTRA_TITLE, q.name);
        break;
      case "folder":
      case "into":
        i = new Intent(Intent.ACTION_OPEN_DOCUMENT_TREE);
        break;
      default:
        // every type: Android knows none for a flash image and would show it greyed out
        i = new Intent(Intent.ACTION_OPEN_DOCUMENT)
            .addCategory(Intent.CATEGORY_OPENABLE)
            .setType("*/*")
            .putExtra(Intent.EXTRA_ALLOW_MULTIPLE, q.what.equals("files"));
    }
    open.put(id, q);
    try {
      window.startActivityForResult(i, CODE + id);
    } catch (ActivityNotFoundException e) {
      say("This device has no app that picks files.");
      answer(id, null);
    }
  }

  /** A picker's answer; false for another's. */
  boolean answered(int code, int result, Intent data) {
    int id = code - CODE;
    if (!open.containsKey(id)) return false;
    answer(id, result == Activity.RESULT_OK ? data : null);
    return true;
  }

  /** The window is gone: whoever waits is told that nothing was picked. */
  void close() {
    for (int id : new ArrayList<>(open.keySet())) answer(id, null);
  }

  private void answer(int id, Intent data) {
    Question q = open.remove(id);
    List<Uri> picked = data == null ? new ArrayList<>() : picked(data);
    if (q.place != null) {
      q.place.complete(picked.isEmpty() ? null : picked.get(0));
      return;
    }
    if (picked.isEmpty()) {
      Core.answered(id, "");
      return;
    }
    COPIER.execute(
        () -> {
          String paths = "";
          try {
            paths = taken(id, q, picked);
          } catch (IOException | RuntimeException e) {
            String why = e.getMessage();
            say(why == null ? "Android did not give the file." : why);
          }
          Core.answered(id, paths);
        });
  }

  private static List<Uri> picked(Intent data) {
    List<Uri> all = new ArrayList<>();
    if (data.getClipData() != null) {
      for (int i = 0; i < data.getClipData().getItemCount(); i++) all.add(data.getClipData().getItemAt(i).getUri());
    } else if (data.getData() != null) {
      all.add(data.getData());
    }
    return all;
  }

  /** What was picked as paths for the core, a line each. */
  private String taken(int id, Question q, List<Uri> picked) throws IOException {
    boolean writes = q.what.equals("save") || q.what.equals("into");
    File folder = new File(writes ? out : in, String.valueOf(id));
    Sounds.delete(folder);
    make(folder);
    if (writes) {
      File at = q.what.equals("save") ? new File(folder, FileNames.clean(q.name)) : folder;
      places.put(at.getPath(), picked.get(0));
      return at.getPath();
    }
    if (q.what.equals("folder")) {
      Uri tree = picked.get(0);
      Uri top = DocumentsContract.buildDocumentUriUsingTree(tree, DocumentsContract.getTreeDocumentId(tree));
      File at = new File(folder, FileNames.clean(name(top)));
      takeFolder(tree, top, at);
      return at.getPath();
    }
    StringBuilder paths = new StringBuilder();
    for (Uri u : picked) {
      File at = FileNames.free(folder, FileNames.clean(name(u)));
      take(u, at);
      paths.append(at.getPath()).append('\n');
    }
    return paths.toString();
  }

  private void take(Uri from, File to) throws IOException {
    long size = size(from);
    if (size + SPARE > to.getParentFile().getUsableSpace()) {
      throw new IOException("There is not enough room on this device for " + to.getName() + ".");
    }
    try (InputStream i = files().openInputStream(from);
        FileOutputStream o = new FileOutputStream(to)) {
      if (i == null) throw new IOException(to.getName() + " does not open.");
      copy(i, o);
    }
  }

  private void takeFolder(Uri tree, Uri folder, File to) throws IOException {
    make(to);
    Uri inside = DocumentsContract.buildChildDocumentsUriUsingTree(tree, DocumentsContract.getDocumentId(folder));
    String[] columns = {Document.COLUMN_DOCUMENT_ID, Document.COLUMN_DISPLAY_NAME, Document.COLUMN_MIME_TYPE};
    try (Cursor c = files().query(inside, columns, null, null, null)) {
      while (c != null && c.moveToNext()) {
        Uri one = DocumentsContract.buildDocumentUriUsingTree(tree, c.getString(0));
        File at = FileNames.free(to, FileNames.clean(c.getString(1)));
        if (Document.MIME_TYPE_DIR.equals(c.getString(2))) takeFolder(tree, one, at);
        else take(one, at);
      }
    }
  }

  @Override
  public String written(String path) throws IOException {
    File from = new File(path);
    Uri to = places.remove(path);
    // one more file beside the one that was asked for: a document stands alone, so its place is asked for too
    if (to == null) to = place(from.getName());
    if (to == null) throw new IOException(from.getName() + " was not saved.");
    try {
      if (from.isDirectory()) {
        giveFolder(from, DocumentsContract.buildDocumentUriUsingTree(to, DocumentsContract.getTreeDocumentId(to)));
        return where(DocumentsContract.buildDocumentUriUsingTree(to, DocumentsContract.getTreeDocumentId(to)));
      }
      give(from, to);
      return where(to);
    } finally {
      Sounds.delete(from);
    }
  }

  /** Where a file of this name goes, asked by the shell itself; null where the person says nowhere. Not on the main
   * thread: it waits. */
  private Uri place(String name) {
    CompletableFuture<Uri> place = new CompletableFuture<>();
    main.post(() -> show(--own, new Question("save", name, place)));
    return place.join();
  }

  /** The file whole in the document, or no document. */
  private void give(File from, Uri to) throws IOException {
    try (InputStream i = new FileInputStream(from);
        OutputStream o = files().openOutputStream(to)) {
      if (o == null) throw new IOException(from.getName() + " cannot be written there.");
      copy(i, o);
    } catch (IOException | RuntimeException e) {
      try {
        DocumentsContract.deleteDocument(files(), to);
      } catch (IOException | RuntimeException left) {
        // the place keeps what it has; the failure is said all the same
      }
      throw e;
    }
  }

  private void giveFolder(File from, Uri to) throws IOException {
    File[] all = from.listFiles();
    if (all == null) throw new IOException(from.getName() + " cannot be read.");
    for (File one : all) {
      String type = one.isDirectory() ? Document.MIME_TYPE_DIR : type(one.getName());
      Uri at = DocumentsContract.createDocument(files(), to, type, one.getName());
      if (at == null) throw new IOException(one.getName() + " cannot be written there.");
      if (one.isDirectory()) giveFolder(one, at);
      else give(one, at);
    }
  }

  private ContentResolver files() {
    return window.getContentResolver();
  }

  private void say(String words) {
    main.post(() -> Toast.makeText(window, words, Toast.LENGTH_LONG).show());
  }

  private static void make(File folder) throws IOException {
    if (!folder.isDirectory() && !folder.mkdirs()) throw new IOException("There is no room on this device.");
  }

  private static void copy(InputStream from, OutputStream to) throws IOException {
    byte[] buffer = new byte[1 << 20];
    for (int n; (n = from.read(buffer)) > 0; ) to.write(buffer, 0, n);
    to.flush();
  }

  /** The document's place in the person's words: its path in the device's storage where it has one, else its name. */
  private String where(Uri u) {
    if ("com.android.externalstorage.documents".equals(u.getAuthority())) {
      String id = DocumentsContract.getDocumentId(u);
      String path = id.substring(id.indexOf(':') + 1);
      if (!path.isEmpty()) return path;
    }
    return name(u);
  }

  private String name(Uri u) {
    try (Cursor c = files().query(u, new String[] {OpenableColumns.DISPLAY_NAME}, null, null, null)) {
      if (c != null && c.moveToFirst() && c.getString(0) != null) return c.getString(0);
    }
    return "file";
  }

  /** Its size, bytes; 0 where nobody says. */
  private long size(Uri u) {
    try (Cursor c = files().query(u, new String[] {OpenableColumns.SIZE}, null, null, null)) {
      return c != null && c.moveToFirst() && !c.isNull(0) ? c.getLong(0) : 0;
    }
  }

  private static String type(String name) {
    String its = MimeTypeMap.getSingleton()
        .getMimeTypeFromExtension(name.substring(name.lastIndexOf('.') + 1).toLowerCase(Locale.ROOT));
    return its == null ? ANY : its;
  }
}
