package app.tekadrop.phone;

import android.content.ContentProvider;
import android.content.ContentResolver;
import android.content.ContentValues;
import android.content.Context;
import android.content.UriMatcher;
import android.database.Cursor;
import android.database.MatrixCursor;
import android.graphics.Bitmap;
import android.graphics.BitmapFactory;
import android.graphics.Matrix;
import android.media.ExifInterface;
import android.net.Uri;
import android.os.ParcelFileDescriptor;
import android.provider.OpenableColumns;
import java.io.File;
import java.io.FileNotFoundException;
import java.io.FileOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;

/**
 * Pictures on the clipboard. Android keeps only an address there, and the app that pastes reads the picture from its
 * owner. This gives out the pictures that came from other devices, only to apps that Android allowed, and only to read.
 */
public final class Clips extends ContentProvider {
    private static final String AUTHORITY = "app.tekadrop.phone.clips";
    private static final String TYPE = "image/png";
    /** The engine takes no larger files. */
    private static final long PNG_MAX = 32L << 20, SOURCE_MAX = 100L << 20;
    /** Larger photos are halved, to fit into the memory of any phone. */
    private static final long PIXELS_MAX = 24_000_000;
    private static final UriMatcher NAMES = new UriMatcher(UriMatcher.NO_MATCH);

    static {
        NAMES.addURI(AUTHORITY, "*", 1);
    }

    static Uri address(String name) {
        return new Uri.Builder().scheme(ContentResolver.SCHEME_CONTENT).authority(AUTHORITY).appendPath(name).build();
    }

    static boolean ours(Uri uri) {
        return AUTHORITY.equals(uri.getAuthority());
    }

    private File file(Uri uri) throws FileNotFoundException {
        String name = uri.getLastPathSegment();
        if (NAMES.match(uri) != 1 || name == null || !name.matches("[0-9a-f-]{36}\\.png")) throw new FileNotFoundException();
        return new File(new File(Engine.data(getContext()), "clip"), name);
    }

    @Override
    public ParcelFileDescriptor openFile(Uri uri, String mode) throws FileNotFoundException {
        if (!"r".equals(mode)) throw new SecurityException("only for reading");
        return ParcelFileDescriptor.open(file(uri), ParcelFileDescriptor.MODE_READ_ONLY);
    }

    @Override
    public String getType(Uri uri) {
        return TYPE;
    }

    @Override
    public Cursor query(Uri uri, String[] wanted, String where, String[] values, String order) {
        String[] columns = wanted == null ? new String[] {OpenableColumns.DISPLAY_NAME, OpenableColumns.SIZE} : wanted;
        MatrixCursor found = new MatrixCursor(columns, 1);
        Object[] row = new Object[columns.length];
        try {
            File file = file(uri);
            for (int i = 0; i < columns.length; i++) {
                if (OpenableColumns.DISPLAY_NAME.equals(columns[i])) row[i] = "TekaDrop.png";
                else if (OpenableColumns.SIZE.equals(columns[i])) row[i] = file.length();
            }
            found.addRow(row);
        } catch (FileNotFoundException e) {
            // An empty answer says the same.
        }
        return found;
    }

    @Override
    public boolean onCreate() {
        return true;
    }

    @Override
    public Uri insert(Uri uri, ContentValues values) {
        throw new UnsupportedOperationException();
    }

    @Override
    public int delete(Uri uri, String where, String[] values) {
        throw new UnsupportedOperationException();
    }

    @Override
    public int update(Uri uri, ContentValues values, String where, String[] args) {
        throw new UnsupportedOperationException();
    }

    // ---- the other direction

    /** Makes a PNG file of a picture that another app put on the clipboard. The caller deletes it. */
    static File read(Context context, Uri uri) throws IOException {
        File source = File.createTempFile("clip", null, context.getCacheDir());
        File result = File.createTempFile("clip", ".png", context.getCacheDir());
        boolean done = false;
        try {
            try (InputStream in = context.getContentResolver().openInputStream(uri); OutputStream out = new FileOutputStream(source)) {
                if (in == null) throw new IOException("no content");
                byte[] buffer = new byte[1 << 16];
                long total = 0;
                int n;
                while ((n = in.read(buffer)) > 0) {
                    total += n;
                    if (total > SOURCE_MAX) throw new IOException("too large");
                    out.write(buffer, 0, n);
                }
            }
            BitmapFactory.Options about = new BitmapFactory.Options();
            about.inJustDecodeBounds = true;
            BitmapFactory.decodeFile(source.getPath(), about);
            if (about.outWidth <= 0 || about.outHeight <= 0) throw new IOException("not a picture");
            long pixels = (long) about.outWidth * about.outHeight;
            if (TYPE.equals(about.outMimeType) && pixels <= PIXELS_MAX && source.length() <= PNG_MAX) {
                if (!source.renameTo(result)) throw new IOException("no room");
                done = true;
                return result;
            }
            BitmapFactory.Options how = new BitmapFactory.Options();
            how.inSampleSize = 1;
            while (pixels / how.inSampleSize / how.inSampleSize > PIXELS_MAX) how.inSampleSize *= 2;
            Bitmap picture = BitmapFactory.decodeFile(source.getPath(), how);
            if (picture == null) throw new IOException("not a picture");
            int turn = turn(source);
            if (turn != 0) {
                Matrix matrix = new Matrix();
                matrix.postRotate(turn);
                picture = Bitmap.createBitmap(picture, 0, 0, picture.getWidth(), picture.getHeight(), matrix, true);
            }
            try (OutputStream out = new FileOutputStream(result)) {
                if (!picture.compress(Bitmap.CompressFormat.PNG, 100, out)) throw new IOException("no room");
            }
            if (result.length() > PNG_MAX) throw new IOException("too large");
            done = true;
            return result;
        } catch (OutOfMemoryError e) {
            throw new IOException("too large", e);
        } finally {
            boolean ignored = source.delete();
            if (!done) ignored = result.delete();
        }
    }

    /** Cameras store photos as the sensor saw them and note how to turn them. */
    private static int turn(File photo) {
        int note;
        try {
            note = new ExifInterface(photo.getPath()).getAttributeInt(ExifInterface.TAG_ORIENTATION, 1);
        } catch (IOException e) {
            return 0;
        }
        switch (note) {
            case ExifInterface.ORIENTATION_ROTATE_90:
                return 90;
            case ExifInterface.ORIENTATION_ROTATE_180:
                return 180;
            case ExifInterface.ORIENTATION_ROTATE_270:
                return 270;
            default:
                return 0;
        }
    }
}
