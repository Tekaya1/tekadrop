package android.util;

public class Log {
    public static int w(String tag, String text) { System.out.println("     log: " + text); return 0; }

    public static int w(String tag, String text, Throwable e) { return w(tag, text + ": " + e); }

    public static int e(String tag, String text, Throwable e) { return w(tag, text, e); }
}
