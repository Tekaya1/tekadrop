package android.os;

import java.io.File;

public class Environment {
    public static final String DIRECTORY_DOWNLOADS = "Download";

    public static File getExternalStoragePublicDirectory(String name) { return new File(System.getProperty("java.io.tmpdir"), name); }
}
