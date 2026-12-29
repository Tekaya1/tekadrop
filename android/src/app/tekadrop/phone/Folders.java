package app.tekadrop.phone;

import android.content.ContentResolver;
import android.content.Context;
import android.content.Intent;
import android.content.UriPermission;
import android.database.Cursor;
import android.net.Uri;
import android.os.ParcelFileDescriptor;
import android.provider.DocumentsContract;
import android.provider.DocumentsContract.Document;
import android.system.ErrnoException;
import android.system.Os;
import android.system.OsConstants;
import android.util.Log;
import java.io.File;
import java.io.FileOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.io.OutputStreamWriter;
import java.io.Writer;
import java.nio.charset.StandardCharsets;
import java.util.ArrayDeque;
import java.util.ArrayList;
import java.util.Collections;
import java.util.Comparator;
import java.util.List;
import org.json.JSONArray;
import org.json.JSONException;
import org.json.JSONObject;

/** Folders that the person chose. Android shows them only as documents, so the engine gets a list and asks for each file. */
final class Folders {
    private static final String TAG = "TekaDrop";
    private static final int FILES_MAX = 100_000, REMEMBERED = 20;
    private static final String[] COLUMNS = {
        Document.COLUMN_DOCUMENT_ID, Document.COLUMN_DISPLAY_NAME, Document.COLUMN_MIME_TYPE,
        Document.COLUMN_SIZE, Document.COLUMN_LAST_MODIFIED, Document.COLUMN_FLAGS,
    };

    private Folders() {}

    private static final class Folder {
        final String id;
        final JSONArray path;

        Folder(String id, JSONArray path) {
            this.id = id;
            this.path = path;
        }
    }

    /** Lists a chosen folder and hands it to the engine. */
    static void send(Context context, Uri tree, Engine engine) throws IOException, JSONException {
        ContentResolver resolver = context.getContentResolver();
        remember(resolver, tree);
        String root = DocumentsContract.getTreeDocumentId(tree);
        File list = File.createTempFile("folder", null, context.getCacheDir());
        int skipped = 0;
        try {
            try (Writer out = new OutputStreamWriter(new java.io.BufferedOutputStream(new FileOutputStream(list)), StandardCharsets.UTF_8)) {
                ArrayDeque<Folder> open = new ArrayDeque<>();
                open.add(new Folder(root, new JSONArray()));
                int count = 0;
                while (!open.isEmpty()) {
                    Folder folder = open.poll();
                    Uri inside = DocumentsContract.buildChildDocumentsUriUsingTree(tree, folder.id);
                    try (Cursor c = resolver.query(inside, COLUMNS, null, null, null)) {
                        if (c == null) throw new IOException("a folder cannot be read");
                        while (c.moveToNext()) {
                            if (++count > FILES_MAX) throw new IOException("too many files");
                            String name = c.getString(1);
                            // Documents of an online service without a size have no file behind them.
                            boolean isFolder = Document.MIME_TYPE_DIR.equals(c.getString(2));
                            if (name == null || (!isFolder && (c.isNull(3) || c.getLong(3) < 0))) {
                                skipped++;
                                continue;
                            }
                            JSONArray path = new JSONArray(folder.path.toString()).put(name);
                            JSONObject line = new JSONObject().put("path", path).put("folder", isFolder);
                            if (!c.isNull(4)) line.put("modified", c.getLong(4));
                            if (isFolder) open.add(new Folder(c.getString(0), path));
                            else line.put("size", c.getLong(3))
                                    .put("uri", DocumentsContract.buildDocumentUriUsingTree(tree, c.getString(0)).toString());
                            out.write(line.toString());
                            out.write('\n');
                        }
                    }
                }
            }
            JSONObject args = new JSONObject().put("name", name(resolver, tree, root)).put("skipped", skipped);
            try (ParcelFileDescriptor file = ParcelFileDescriptor.open(list, ParcelFileDescriptor.MODE_READ_ONLY)) {
                if (!engine.command("shell_add_folder", args, file.getFileDescriptor())) throw new IOException("the engine is not there");
            }
        } finally {
            if (!list.delete()) Log.w(TAG, "a list stays");
        }
    }

    private static String name(ContentResolver resolver, Uri tree, String root) {
        Uri self = DocumentsContract.buildDocumentUriUsingTree(tree, root);
        try (Cursor c = resolver.query(self, new String[] {Document.COLUMN_DISPLAY_NAME}, null, null, null)) {
            if (c != null && c.moveToFirst() && c.getString(0) != null) return c.getString(0);
        }
        return "Folder";
    }

    /** The permission has to outlive the window, because sending can take long. Android keeps a limited number. */
    private static void remember(ContentResolver resolver, Uri tree) {
        try {
            resolver.takePersistableUriPermission(tree, Intent.FLAG_GRANT_READ_URI_PERMISSION);
        } catch (SecurityException e) {
            Log.w(TAG, "this folder can be read only while the window is open");
        }
        List<UriPermission> all = new ArrayList<>(resolver.getPersistedUriPermissions());
        Collections.sort(all, new Comparator<UriPermission>() {
            @Override
            public int compare(UriPermission a, UriPermission b) {
                return Long.compare(b.getPersistedTime(), a.getPersistedTime());
            }
        });
        for (int i = REMEMBERED; i < all.size(); i++) {
            resolver.releasePersistableUriPermission(all.get(i).getUri(), Intent.FLAG_GRANT_READ_URI_PERMISSION);
        }
    }

    /** Opens a file for the engine; it asks when the turn of the file comes. */
    static void open(Context context, Engine engine, long number, Uri uri) {
        JSONObject args = new JSONObject();
        try {
            args.put("number", number);
            try (ParcelFileDescriptor file = real(context, uri)) {
                engine.command("shell_opened", args, file.getFileDescriptor());
                return;
            } catch (IOException | RuntimeException | ErrnoException e) {
                Log.w(TAG, "a file of a folder could not be opened", e);
            }
            // Without a file: the engine goes on with the next one.
            engine.command("shell_opened", args);
        } catch (JSONException e) {
            throw new IllegalStateException(e);
        }
    }

    private static ParcelFileDescriptor real(Context context, Uri uri) throws IOException, ErrnoException {
        if (!ContentResolver.SCHEME_CONTENT.equals(uri.getScheme())) throw new IOException("not a document");
        ParcelFileDescriptor file = context.getContentResolver().openFileDescriptor(uri, "r");
        if (file == null) throw new IOException("no file");
        if (OsConstants.S_ISREG(Os.fstat(file.getFileDescriptor()).st_mode)) return file;
        // It streams from somewhere. The engine needs to read at any place, so make a copy; its name can go at once.
        File copy = File.createTempFile("stream", null, context.getCacheDir());
        try (InputStream in = new ParcelFileDescriptor.AutoCloseInputStream(file); OutputStream out = new FileOutputStream(copy)) {
            byte[] buffer = new byte[1 << 16];
            int n;
            while ((n = in.read(buffer)) > 0) out.write(buffer, 0, n);
            return ParcelFileDescriptor.open(copy, ParcelFileDescriptor.MODE_READ_ONLY);
        } finally {
            if (!copy.delete()) Log.w(TAG, "a copy stays");
        }
    }
}
