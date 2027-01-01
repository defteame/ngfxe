// SPDX-License-Identifier: MPL-2.0
package com.ngfxe;

import android.app.Activity;
import android.app.AlertDialog;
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
import android.webkit.ValueCallback;
import android.widget.Toast;
import java.io.File;
import java.io.FileOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.nio.ByteBuffer;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.concurrent.CompletableFuture;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;

/**
 * The core's file dialogs, by Android's own pickers. The core reads and writes by path, and what a person picks here is
 * no path: a picked document is copied into the app's cache first, and what the core writes for the person goes into a
 * folder of the app's before it goes into the document they chose. The app asks for no right to the device's files.
 */
final class Documents implements Core.Files {
  /** The first request code of ours; a question's number is added to it. */
  private static final int CODE = 0x4000;

  /** The most a folder may hold, in files and in bytes: what is more is no phone's, but a device's whole storage picked
   * by mistake. */
  private static final int FILES_MAX = 5000;
  private static final long BYTES_MAX = 2L << 30;

  /** One after the other, and never on the main thread. */
  private static final ExecutorService COPIER =
      Executors.newSingleThreadExecutor(r -> new Thread(r, "ngfxe-files"));

  /** The process has cleared what an earlier one left of them. */
  private static boolean cleared;

  private final Activity window;
  private final File in;
  private final File out;
  private final Handler main = new Handler(Looper.getMainLooper());

  /** The questions whose pickers are open, each with what it asks for; the main thread's. */
  private final Map<Integer, Question> open = new HashMap<>();

  /** The copying that is under way, shown to the person. */
  private volatile CopyingDialog copying;

  /** The last number of a question of the shell's own; the core's count up from 1. */
  private int own;

  private static final class Question {
    final String what;
    final String name;

    /** Who waits for the place, where the shell itself asked. */
    final CompletableFuture<Uri> place;

    /** The page's own field that waits for files, and what it takes ({@link FileNames#media}). */
    ValueCallback<Uri[]> field;
    String[] media = {};

    Question(String what, String name, CompletableFuture<Uri> place) {
      this.what = what;
      this.name = name;
      this.place = place;
    }
  }

  Documents(Activity window) {
    this.window = window;
    // Android clears the cache when the device is short of room: right for copies the core has read, not for a file on
    // its way to the person
    in = new File(window.getCacheDir(), "documents");
    out = new File(window.getNoBackupFilesDir(), "documents");
    if (!cleared) {
      Sounds.delete(in);
      Sounds.delete(out);
      COPIER.execute(
          () -> {
            String left = Places.left(window.getApplicationContext());
            if (left != null) main.post(() -> tell(left));
          });
    }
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
            .setType(Places.type(q.name))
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
        if (q.media.length > 0) i.putExtra(Intent.EXTRA_MIME_TYPES, q.media);
    }
    // Android 10's pickers list Downloads alone until a person finds "Show internal storage" in their menu: asked for here
    i.putExtra("android.provider.extra.SHOW_ADVANCED", true);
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
    CopyingDialog dialog = copying;
    if (dialog != null) dialog.close();
  }

  private void answer(int id, Intent data) {
    Question q = open.remove(id);
    List<Uri> picked = data == null ? new ArrayList<>() : picked(data);
    if (q.place != null) {
      q.place.complete(picked.isEmpty() ? null : picked.get(0));
      return;
    }
    if (q.field != null) {
      // told even of nothing: a field that got no answer never opens again
      q.field.onReceiveValue(picked.isEmpty() ? null : picked.toArray(new Uri[0]));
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
          } catch (Copying.Stopped e) {
            // by the person: as if nothing had been picked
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
      Places.put(window.getApplicationContext(), at.getPath(), picked.get(0));
      return at.getPath();
    }
    CopyingDialog dialog = new CopyingDialog(window);
    copying = dialog;
    try {
      Picked all = new Picked();
      StringBuilder paths = new StringBuilder();
      if (q.what.equals("folder")) {
        Uri tree = picked.get(0);
        Uri top = DocumentsContract.buildDocumentUriUsingTree(tree, DocumentsContract.getTreeDocumentId(tree));
        File at = new File(folder, FileNames.clean(name(top)));
        look(tree, top, at, all, dialog);
        paths.append(at.getPath());
      } else {
        for (Uri u : picked) {
          File at = spot(folder, name(u));
          all.add(u, at, size(u));
          paths.append(at.getPath()).append('\n');
        }
      }
      // a flash image or a card made of what is copied takes about as much again, and is no use half written
      Copying.room(folder, 2 * all.bytes);
      Copying job = new Copying(all.bytes, dialog);
      dialog.stops(job);
      for (Map.Entry<File, Uri> one : all.files.entrySet()) take(one.getValue(), one.getKey(), job);
      return paths.toString();
    } catch (IOException | RuntimeException e) {
      Sounds.delete(folder);
      // filled up by something else since the room was looked at
      if (Places.full(e)) throw new IOException(Copying.NO_ROOM, e);
      throw e;
    } finally {
      copying = null;
      dialog.close();
    }
  }

  /** What there is to copy: where each file goes, and its document. */
  private static final class Picked {
    final Map<File, Uri> files = new LinkedHashMap<>();
    long bytes;

    /** One more; its size is 0 where nobody says. */
    void add(Uri from, File to, long size) {
      files.put(to, from);
      bytes += size;
    }
  }

  /** A document of this name gets its place in `folder`: an empty file, so that the next one of the name gets another. */
  private static File spot(File folder, String name) throws IOException {
    File at = FileNames.free(folder, FileNames.clean(name));
    if (!at.createNewFile()) throw new IOException(at.getName() + " cannot be copied.");
    return at;
  }

  private void take(Uri from, File to, Copying job) throws IOException {
    try (InputStream i = files().openInputStream(from);
        FileOutputStream o = new FileOutputStream(to)) {
      if (i == null) throw new IOException(to.getName() + " does not open.");
      job.copy(i, o);
    }
  }

  /** What is in the document folder `from`, with the folders in it: each folder made under `to`, each file onto `all`. */
  private void look(Uri tree, Uri from, File to, Picked all, CopyingDialog dialog) throws IOException {
    make(to);
    Uri inside = DocumentsContract.buildChildDocumentsUriUsingTree(tree, DocumentsContract.getDocumentId(from));
    String[] columns = {
      Document.COLUMN_DOCUMENT_ID, Document.COLUMN_DISPLAY_NAME, Document.COLUMN_MIME_TYPE, Document.COLUMN_SIZE
    };
    try (Cursor c = files().query(inside, columns, null, null, null)) {
      while (c != null && c.moveToNext()) {
        if (dialog.cancelled()) throw new Copying.Stopped();
        Uri it = DocumentsContract.buildDocumentUriUsingTree(tree, c.getString(0));
        String name = c.getString(1) == null ? "file" : c.getString(1);
        if (Document.MIME_TYPE_DIR.equals(c.getString(2))) {
          look(tree, it, FileNames.free(to, FileNames.clean(name)), all, dialog);
          continue;
        }
        all.add(it, spot(to, name), c.isNull(3) ? 0 : c.getLong(3));
        if (all.files.size() > FILES_MAX || all.bytes > BYTES_MAX) {
          throw new IOException("There is too much in that folder. Choose the one with the phone's files alone.");
        }
      }
    }
  }

  /** One more file beside the one that was asked for: a document stands alone, so its place is asked for too. */
  @Override
  public String written(String path) throws IOException {
    File from = new File(path);
    if (!Places.has(path)) {
      Uri to = place(from.getName());
      if (to == null) {
        Sounds.delete(from);
        throw new IOException(from.getName() + " was not saved.");
      }
      Places.put(window.getApplicationContext(), path, to);
    }
    return Places.give(window.getApplicationContext(), from);
  }

  @Override
  public void open(String folder) {
    Folders.open(window, folder);
  }

  @Override
  public String shot(String name, byte[] png) throws IOException {
    return Shots.keep(window, name, png);
  }

  /** Files that another app opens with this one or shares to it, copied as picked ones are. An intent that brings none is
   * no matter of ours. */
  void shared(Intent from) {
    List<Uri> files = new ArrayList<>();
    try {
      String does = from.getAction();
      if (Intent.ACTION_VIEW.equals(does)) {
        files.add(from.getData());
      } else if (Intent.ACTION_SEND.equals(does)) {
        files.add(from.getParcelableExtra(Intent.EXTRA_STREAM));
      } else if (Intent.ACTION_SEND_MULTIPLE.equals(does)) {
        files.addAll(from.getParcelableArrayListExtra(Intent.EXTRA_STREAM));
      } else {
        return;
      }
    } catch (RuntimeException e) {
      // any app may send anything
      files.clear();
    }
    // a path would be read with this app's rights, not with those of who gave it
    files.removeIf(f -> f == null || !ContentResolver.SCHEME_CONTENT.equals(f.getScheme()));
    if (files.isEmpty()) {
      say("There is no file in what was shared.");
      return;
    }
    int id = --own;
    COPIER.execute(
        () -> {
          try {
            Core.shared(taken(id, new Question("files", "", null), files));
          } catch (Copying.Stopped e) {
            // the person's own word: nothing to say
          } catch (IOException | RuntimeException e) {
            String why = e.getMessage();
            say(why == null ? "Android did not give the file." : why);
          }
        });
  }

  /** Files for a field of the page's (a picture for a message, a skin's outlines), which reads them itself. On the main
   * thread. */
  void choose(ValueCallback<Uri[]> field, boolean many, String[] accepts) {
    Question q = new Question(many ? "files" : "file", "", null);
    q.field = field;
    q.media = FileNames.media(accepts);
    show(--own, q);
  }

  /** A file the page made, for a place the person chooses: its name's length in four bytes, its name (UTF-8), what it
   * holds (`@ngfxe/host-web`'s transport.ts, `shellSaves`). */
  void save(byte[] file) {
    COPIER.execute(
        () -> {
          try {
            ByteBuffer b = ByteBuffer.wrap(file);
            byte[] name = new byte[b.getInt()];
            b.get(name);
            File folder = new File(out, "page");
            Sounds.delete(folder);
            make(folder);
            File at = new File(folder, FileNames.clean(new String(name, StandardCharsets.UTF_8)));
            try (FileOutputStream o = new FileOutputStream(at)) {
              o.write(file, b.position(), b.remaining());
            }
            say("Saved: " + written(at.getPath()));
          } catch (IOException | RuntimeException e) {
            String why = e.getMessage();
            say(why == null ? "Android did not take the file." : why);
          }
        });
  }

  /** Where a file of this name goes, asked by the shell itself; null where the person says nowhere. Not on the main
   * thread: it waits. */
  private Uri place(String name) {
    CompletableFuture<Uri> place = new CompletableFuture<>();
    main.post(() -> show(--own, new Question("save", name, place)));
    return place.join();
  }

  private ContentResolver files() {
    return window.getContentResolver();
  }

  /** What an ended app left unsaved is told until the person has seen it: a toast would have room for half of it. */
  private void tell(String words) {
    if (window.isFinishing() || window.isDestroyed()) return;
    new AlertDialog.Builder(window).setTitle("Not saved").setMessage(words).setPositiveButton("OK", null).show();
  }

  private void say(String words) {
    main.post(() -> Toast.makeText(window, words, Toast.LENGTH_LONG).show());
  }

  private static void make(File folder) throws IOException {
    if (!folder.isDirectory() && !folder.mkdirs()) throw new IOException("There is no room on this device.");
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
}
