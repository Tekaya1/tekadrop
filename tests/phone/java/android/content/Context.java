package android.content;

import java.io.File;

public class Context {
    private final File root;
    private final String programs;

    public Context(File root, String programs) { this.root = root; this.programs = programs; }

    public File getFilesDir() { return root; }

    public File getCacheDir() { return root; }

    public Object getContentResolver() { return null; }

    public android.content.pm.ApplicationInfo getApplicationInfo() {
        android.content.pm.ApplicationInfo info = new android.content.pm.ApplicationInfo();
        info.nativeLibraryDir = programs;
        return info;
    }
}
