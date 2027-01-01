// SPDX-License-Identifier: MPL-2.0
package com.ngfxe;

import android.app.Activity;
import android.content.ActivityNotFoundException;
import android.content.Context;
import android.content.Intent;
import android.content.pm.ApplicationInfo;
import android.content.res.AssetFileDescriptor;
import android.database.Cursor;
import android.database.MatrixCursor;
import android.graphics.Point;
import android.net.Uri;
import android.os.CancellationSignal;
import android.os.ParcelFileDescriptor;
import android.provider.DocumentsContract;
import android.provider.DocumentsContract.Document;
import android.provider.DocumentsContract.Root;
import android.provider.DocumentsProvider;
import android.widget.Toast;
import java.io.File;
import java.io.FileNotFoundException;
import java.util.LinkedList;

/**
 * The phones' folders in the device's own Files app, to look at, to copy from and to share from: their screenshots,
 * snapshots, sounds and logs. Nothing else of the app's is shown, and nothing is written or deleted by this way, since a
 * phone that runs has its files open. Only the system's Files app reaches it (MANAGE_DOCUMENTS), another app the one
 * document that a person picks for it there.
 */
public final class Folders extends DocumentsProvider {
  private static final String ROOT = "phones";

  /** A list of a provider's, which the Files app opens where it does not open one folder. */
  private static final String TYPE_ROOT = "vnd.android.document/root";

  private static final String[] ROOTS = {
    Root.COLUMN_ROOT_ID, Root.COLUMN_DOCUMENT_ID, Root.COLUMN_TITLE, Root.COLUMN_ICON, Root.COLUMN_FLAGS
  };
  private static final String[] DOCUMENTS = {
    Document.COLUMN_DOCUMENT_ID, Document.COLUMN_DISPLAY_NAME, Document.COLUMN_MIME_TYPE, Document.COLUMN_SIZE,
    Document.COLUMN_LAST_MODIFIED, Document.COLUMN_FLAGS
  };

  /** Shows a phone's folder in the Files app; on any thread. Another folder of the app's is not shown. */
  static void open(Activity window, String path) {
    File top = top(window);
    File folder = new File(path);
    if (!Inside.under(top, folder)) return;
    String of = authority(window);
    Uri one = DocumentsContract.buildDocumentUri(of, Inside.id(top, folder));
    window.runOnUiThread(
        () -> {
          if (shown(window, one, Document.MIME_TYPE_DIR)) return;
          if (shown(window, DocumentsContract.buildRootUri(of, ROOT), TYPE_ROOT)) return;
          Toast.makeText(window, "Open the device's Files app: ngfxe is in its menu.", Toast.LENGTH_LONG).show();
        });
  }

  private static boolean shown(Activity window, Uri what, String type) {
    try {
      window.startActivity(new Intent(Intent.ACTION_VIEW)
          .setDataAndType(what, type)
          .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION));
      return true;
    } catch (ActivityNotFoundException | SecurityException e) {
      return false;
    }
  }

  private static String authority(Context app) {
    return app.getPackageName() + ".folders";
  }

  /** The folder a person may look into. Beside it lie the images, and beside those the settings and the registries with
   * their access codes: none of them is here. */
  private static File top(Context app) {
    return new File(app.getFilesDir(), "data/phones");
  }

  private File top() {
    return top(getContext());
  }

  private File at(String id) throws FileNotFoundException {
    return Inside.file(top(), id);
  }

  @Override
  public boolean onCreate() {
    return true;
  }

  @Override
  public Cursor queryRoots(String[] columns) {
    MatrixCursor c = new MatrixCursor(columns == null ? ROOTS : columns);
    ApplicationInfo app = getContext().getApplicationInfo();
    // before the first phone there is nothing to look at
    if (!top().isDirectory()) return c;
    c.newRow()
        .add(Root.COLUMN_ROOT_ID, ROOT)
        .add(Root.COLUMN_DOCUMENT_ID, Inside.TOP)
        .add(Root.COLUMN_TITLE, name())
        .add(Root.COLUMN_ICON, app.icon)
        .add(Root.COLUMN_FLAGS, Root.FLAG_LOCAL_ONLY | Root.FLAG_SUPPORTS_IS_CHILD);
    return c;
  }

  @Override
  public Cursor queryDocument(String id, String[] columns) throws FileNotFoundException {
    MatrixCursor c = new MatrixCursor(columns == null ? DOCUMENTS : columns);
    row(c, at(id));
    return c;
  }

  @Override
  public Cursor queryChildDocuments(String id, String[] columns, String order) throws FileNotFoundException {
    MatrixCursor c = new MatrixCursor(columns == null ? DOCUMENTS : columns);
    File[] in = at(id).listFiles();
    if (in != null) for (File f : in) row(c, f);
    return c;
  }

  /** The app's own name. */
  private String name() {
    return getContext().getApplicationInfo().loadLabel(getContext().getPackageManager()).toString();
  }

  private void row(MatrixCursor c, File f) {
    boolean folder = f.isDirectory();
    String type = folder ? Document.MIME_TYPE_DIR : Places.type(f.getName());
    MatrixCursor.RowBuilder r = c.newRow()
        .add(Document.COLUMN_DOCUMENT_ID, Inside.id(top(), f))
        .add(Document.COLUMN_DISPLAY_NAME, f.equals(top()) ? name() : f.getName())
        .add(Document.COLUMN_MIME_TYPE, type)
        .add(Document.COLUMN_LAST_MODIFIED, f.lastModified())
        .add(Document.COLUMN_FLAGS, type.startsWith("image/") ? Document.FLAG_SUPPORTS_THUMBNAIL : 0);
    if (!folder) r.add(Document.COLUMN_SIZE, f.length());
  }

  @Override
  public String getDocumentType(String id) throws FileNotFoundException {
    File f = at(id);
    return f.isDirectory() ? Document.MIME_TYPE_DIR : Places.type(f.getName());
  }

  @Override
  public boolean isChildDocument(String parent, String id) {
    return Inside.holds(parent, id);
  }

  /** The way down to a document: with it the Files app opens at a folder and can go up from there. */
  @Override
  public DocumentsContract.Path findDocumentPath(String from, String id) throws FileNotFoundException {
    File end = at(from == null ? Inside.TOP : from);
    LinkedList<String> way = new LinkedList<>();
    for (File f = at(id); f != null; f = f.getParentFile()) {
      way.addFirst(Inside.id(top(), f));
      if (f.equals(end)) return new DocumentsContract.Path(from == null ? ROOT : null, way);
    }
    throw new FileNotFoundException(id);
  }

  @Override
  public ParcelFileDescriptor openDocument(String id, String mode, CancellationSignal stop)
      throws FileNotFoundException {
    if (!mode.equals("r")) throw new FileNotFoundException("ngfxe's folders are to look at");
    return ParcelFileDescriptor.open(at(id), ParcelFileDescriptor.MODE_READ_ONLY);
  }

  /** A phone's picture is small enough to be its own thumbnail. */
  @Override
  public AssetFileDescriptor openDocumentThumbnail(String id, Point size, CancellationSignal stop)
      throws FileNotFoundException {
    return new AssetFileDescriptor(openDocument(id, "r", stop), 0, AssetFileDescriptor.UNKNOWN_LENGTH);
  }
}
