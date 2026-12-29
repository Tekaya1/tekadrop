package app.tekadrop.phone;

import android.app.DownloadManager;
import android.app.Notification;
import android.app.NotificationManager;
import android.app.PendingIntent;
import android.app.Service;
import android.content.ActivityNotFoundException;
import android.content.ClipData;
import android.content.ClipDescription;
import android.content.ClipboardManager;
import android.content.ContentResolver;
import android.content.Context;
import android.content.Intent;
import android.content.SharedPreferences;
import android.media.MediaScannerConnection;
import android.net.ConnectivityManager;
import android.net.LinkProperties;
import android.net.Network;
import android.net.NetworkCapabilities;
import android.net.NetworkRequest;
import android.net.Uri;
import android.net.wifi.WifiManager;
import android.os.Handler;
import android.os.IBinder;
import android.os.Looper;
import android.os.ParcelFileDescriptor;
import android.os.PowerManager;
import android.util.Log;
import android.widget.Toast;
import java.io.File;
import java.io.FileOutputStream;
import java.io.IOException;
import java.io.OutputStreamWriter;
import java.io.Writer;
import java.net.Inet4Address;
import java.net.InterfaceAddress;
import java.net.NetworkInterface;
import java.net.SocketException;
import java.nio.charset.StandardCharsets;
import java.util.Collections;
import org.json.JSONException;
import org.json.JSONObject;

/** Keeps TekaDrop reachable while its window is closed, and does for the engine what only an app may do. */
public final class TekaDropService extends Service implements Engine.Listener {
    static final String QUIT = "app.tekadrop.phone.QUIT";
    private static final String TAG = "TekaDrop";
    private static final String RUNNING = "running", NEWS = "news";

    /** Set while it runs. Everything lives in one process. */
    static volatile TekaDropService instance;

    private final Handler main = new Handler(Looper.getMainLooper());
    private Engine engine;
    private WifiManager.MulticastLock multicast;
    private WifiManager.WifiLock wifi;
    private PowerManager.WakeLock awake;
    private ConnectivityManager.NetworkCallback network;
    private int nextNotification = 10;
    private String written;
    volatile boolean sharing;
    volatile boolean dark = true;

    static void start(Context context) {
        Newer.startForegroundService(context, new Intent(context, TekaDropService.class));
    }

    @Override
    public void onCreate() {
        super.onCreate();
        NotificationManager manager = (NotificationManager) getSystemService(NOTIFICATION_SERVICE);
        Newer.channel(manager, RUNNING, getString(R.string.channel_running), Newer.LOW);
        Newer.channel(manager, NEWS, getString(R.string.channel_news), Newer.HIGH);
        try {
            startForeground(1, permanent());
        } catch (RuntimeException e) {
            // Android may refuse this when it restarts the service by itself.
            Log.w(TAG, "not allowed to run in the background now", e);
            stopSelf();
            return;
        }

        WifiManager wifiManager = (WifiManager) getApplicationContext().getSystemService(WIFI_SERVICE);
        // Without it Android drops the messages with which devices find each other.
        multicast = wifiManager.createMulticastLock("tekadrop");
        multicast.setReferenceCounted(false);
        multicast.acquire();
        wifi = wifiManager.createWifiLock(WifiManager.WIFI_MODE_FULL_HIGH_PERF, "tekadrop");
        wifi.setReferenceCounted(false);
        awake = ((PowerManager) getSystemService(POWER_SERVICE)).newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "tekadrop:transfer");
        awake.setReferenceCounted(false);

        deleteOldCopies();
        writeInterfaces();
        engine = new Engine(this, this);
        try {
            engine.start();
        } catch (IOException e) {
            Log.e(TAG, "no socket for the engine", e);
            stopSelf();
            return;
        }
        watchNetwork();
        instance = this;
        MainActivity window = MainActivity.instance;
        if (window != null) window.engineReady();
    }

    @Override
    public int onStartCommand(Intent intent, int flags, int startId) {
        if (intent != null && QUIT.equals(intent.getAction())) quit();
        return START_STICKY;
    }

    @Override
    public IBinder onBind(Intent intent) {
        return null;
    }

    void quit() {
        MainActivity window = MainActivity.instance;
        if (window != null) window.finishAndRemoveTask();
        stopForeground(true);
        stopSelf();
    }

    @Override
    public void onDestroy() {
        instance = null;
        if (network != null) ((ConnectivityManager) getSystemService(CONNECTIVITY_SERVICE)).unregisterNetworkCallback(network);
        if (engine != null) engine.stop();
        if (multicast != null) multicast.release();
        setBusy(false);
        super.onDestroy();
    }

    // ---- network

    private void watchNetwork() {
        network = new ConnectivityManager.NetworkCallback() {
            @Override
            public void onLinkPropertiesChanged(Network n, LinkProperties p) {
                networkChanged();
            }

            @Override
            public void onLost(Network n) {
                networkChanged();
            }
        };
        NetworkRequest local = new NetworkRequest.Builder()
                .addTransportType(NetworkCapabilities.TRANSPORT_WIFI)
                .addTransportType(NetworkCapabilities.TRANSPORT_ETHERNET)
                .removeCapability(NetworkCapabilities.NET_CAPABILITY_INTERNET)
                .build();
        ((ConnectivityManager) getSystemService(CONNECTIVITY_SERVICE)).registerNetworkCallback(local, network);
    }

    void lookAtNetworks() {
        if (writeInterfaces()) engine.command("shell_network", new JSONObject());
    }

    private void networkChanged() {
        writeInterfaces();
        engine.command("shell_network", new JSONObject());
    }

    /** Addresses on local networks, for the engine. Mobile data and VPNs are left out. True when they are new. */
    private synchronized boolean writeInterfaces() {
        StringBuilder lines = new StringBuilder();
        try {
            for (NetworkInterface i : Collections.list(NetworkInterface.getNetworkInterfaces())) {
                if (!i.isUp() || i.isLoopback() || i.isPointToPoint() || i.isVirtual()) continue;
                String name = i.getName();
                if (name.startsWith("rmnet") || name.startsWith("ccmni") || name.startsWith("dummy")) continue;
                for (InterfaceAddress a : i.getInterfaceAddresses()) {
                    if (a.getAddress() instanceof Inet4Address) {
                        lines.append(name).append(' ').append(i.getIndex()).append(' ')
                                .append(a.getAddress().getHostAddress()).append(' ')
                                .append(a.getNetworkPrefixLength()).append('\n');
                    }
                }
            }
        } catch (SocketException | NullPointerException e) {
            Log.w(TAG, "the networks could not be read", e);
        }
        if (lines.toString().equals(written)) return false;
        File file = Engine.interfaces(this), fresh = new File(file.getPath() + ".new");
        try (Writer out = new OutputStreamWriter(new FileOutputStream(fresh), StandardCharsets.UTF_8)) {
            out.write(lines.toString());
        } catch (IOException e) {
            Log.w(TAG, "the networks could not be saved", e);
            return false;
        }
        if (!fresh.renameTo(file)) {
            Log.w(TAG, "the networks could not be saved");
            return false;
        }
        written = lines.toString();
        return true;
    }

    // ---- messages from the engine

    @Override
    public void onLine(final String line) {
        // Most lines are for the interface and need no look inside.
        if (!line.startsWith("{") || !line.contains("\"shell\":")) {
            toWindow(line);
            return;
        }
        final JSONObject message;
        try {
            message = new JSONObject(line);
        } catch (JSONException e) {
            Log.w(TAG, "a message from the engine was not understood");
            return;
        }
        if (!message.has("shell")) {
            toWindow(line);
            return;
        }
        main.post(new Runnable() {
            @Override
            public void run() {
                handle(message);
            }
        });
    }

    private void toWindow(final String line) {
        main.post(new Runnable() {
            @Override
            public void run() {
                MainActivity window = MainActivity.instance;
                if (window != null) window.deliver(line);
            }
        });
    }

    private void handle(JSONObject m) {
        switch (m.optString("shell")) {
            case "settings":
                sharing = m.optBoolean("sharing");
                dark = m.optBoolean("dark", true);
                if (MainActivity.instance != null) MainActivity.instance.applyLook();
                break;
            case "clipboard":
                fillClipboard(m.optString("text"));
                break;
            case "clipboard_picture":
                fillClipboard(Clips.address(m.optString("name")));
                break;
            case "open_file":
                final long number = m.optLong("number");
                final Uri wanted = Uri.parse(m.optString("uri"));
                new Thread("open") {
                    @Override
                    public void run() {
                        Folders.open(TekaDropService.this, engine, number, wanted);
                    }
                }.start();
                break;
            case "open":
                open(new Intent(Intent.ACTION_VIEW, Uri.parse(m.optString("url"))));
                break;
            case "busy":
                setBusy(m.optBoolean("on"));
                break;
            case "received":
                register(new File(m.optString("path")));
                break;
            case "show":
                show(new File(m.optString("path")), m.optBoolean("folder"));
                break;
            case "notify":
                notifyNews(m.optString("kind"), m.optString("text"));
                break;
            default:
                break;
        }
    }

    @Override
    public void onGivenUp() {
        main.post(new Runnable() {
            @Override
            public void run() {
                Toast.makeText(TekaDropService.this, R.string.stopped, Toast.LENGTH_LONG).show();
            }
        });
    }

    void send(String line) {
        engine.send(line);
    }

    Engine engine() {
        return engine;
    }

    /** Processor and Wi-Fi stay awake while something is transferred, with the screen off too. */
    private void setBusy(boolean busy) {
        if (awake == null) return;
        if (busy) {
            awake.acquire(3 * 60 * 60 * 1000L);
            wifi.acquire();
        } else {
            if (awake.isHeld()) awake.release();
            if (wifi.isHeld()) wifi.release();
        }
    }

    // ---- clipboard

    private void fillClipboard(String text) {
        fillClipboard(ClipData.newPlainText("TekaDrop", text));
    }

    private void fillClipboard(Uri picture) {
        fillClipboard(new ClipData("TekaDrop", new String[] {"image/png"}, new ClipData.Item(picture)));
    }

    private void fillClipboard(ClipData clip) {
        ClipboardManager clipboard = (ClipboardManager) getSystemService(CLIPBOARD_SERVICE);
        try {
            clipboard.setPrimaryClip(clip);
        } catch (RuntimeException e) {
            // Too large for Android, or refused by the maker of the phone.
            Log.w(TAG, "the clipboard was not filled", e);
        }
    }

    static String clipboardText(Context context) {
        ClipData clip = ((ClipboardManager) context.getSystemService(CLIPBOARD_SERVICE)).getPrimaryClip();
        if (clip == null || clip.getItemCount() == 0) return null;
        CharSequence text = clip.getItemAt(0).getText();
        return text == null || text.toString().trim().isEmpty() ? null : text.toString();
    }

    /** The address of a copied picture. {@code null} for anything else, also for one that came from another device. */
    static Uri clipboardPicture(Context context) {
        ClipData clip = ((ClipboardManager) context.getSystemService(CLIPBOARD_SERVICE)).getPrimaryClip();
        if (clip == null || clip.getItemCount() == 0) return null;
        Uri uri = clip.getItemAt(0).getUri();
        if (uri == null || !ContentResolver.SCHEME_CONTENT.equals(uri.getScheme()) || Clips.ours(uri)) return null;
        String type = clip.getDescription().hasMimeType("image/*") ? "image/" : context.getContentResolver().getType(uri);
        return type != null && type.startsWith("image/") ? uri : null;
    }

    /** Hands a copied picture to the engine, away from the main thread. */
    void sendPicture(final Uri uri, final JSONObject message) {
        new Thread("picture") {
            @Override
            public void run() {
                File png = null;
                try {
                    png = Clips.read(TekaDropService.this, uri);
                    try (ParcelFileDescriptor file = ParcelFileDescriptor.open(png, ParcelFileDescriptor.MODE_READ_ONLY)) {
                        if (engine.send(message.toString(), file.getFileDescriptor())) return;
                    }
                } catch (IOException | RuntimeException e) {
                    Log.w(TAG, "a copied picture could not be read", e);
                } finally {
                    if (png != null && !png.delete()) Log.w(TAG, "a copied picture stays");
                }
                main.post(new Runnable() {
                    @Override
                    public void run() {
                        Toast.makeText(TekaDropService.this, R.string.picture_failed, Toast.LENGTH_LONG).show();
                        // The interface may be waiting for an answer.
                        if (MainActivity.instance != null) MainActivity.instance.cancelled(message.optLong("id"));
                    }
                });
            }
        }.start();
    }

    /**
     * Shares what was copied on the phone. Android allows reading only while a window of ours is in front, so this
     * runs when one opens. Without {@code asked}, only something fresh is taken, and only once: an old text must not
     * replace what was copied on the computer since.
     */
    boolean shareClipboard(boolean asked) {
        if (!sharing) return false;
        ClipDescription about = ((ClipboardManager) getSystemService(CLIPBOARD_SERVICE)).getPrimaryClipDescription();
        if (about == null) return false;
        SharedPreferences memory = getSharedPreferences("clipboard", MODE_PRIVATE);
        long time = Newer.time(about);
        boolean fresh = time != memory.getLong("last", 0) && System.currentTimeMillis() - time < 5 * 60 * 1000;
        if (!asked && !fresh) return false;
        String text = clipboardText(this);
        Uri picture = text == null ? clipboardPicture(this) : null;
        if (text == null && picture == null) return false;
        memory.edit().putLong("last", time).apply();
        try {
            if (picture != null) {
                // Zero: nobody waits for the answer.
                sendPicture(picture, new JSONObject().put("id", 0).put("cmd", "shell_copied_picture")
                        .put("args", new JSONObject().put("secret", Newer.secret(about))));
                return true;
            }
            engine.command("shell_copied", new JSONObject().put("text", text).put("secret", Newer.secret(about)));
        } catch (JSONException e) {
            throw new IllegalStateException(e);
        }
        return true;
    }

    // ---- files

    /** Copies made for files that Android could not hand over directly. */
    static File copies(Context context) {
        return new File(context.getCacheDir(), "outgoing");
    }

    private void deleteOldCopies() {
        File[] folders = copies(this).listFiles();
        if (folders == null) return;
        for (File folder : folders) {
            File[] files = folder.listFiles();
            if (files != null) for (File f : files) if (!f.delete()) Log.w(TAG, "an old copy stays");
            if (!folder.delete()) Log.w(TAG, "an old copy stays");
        }
    }

    /** Makes a received file visible to the gallery and other apps. */
    private void register(File file) {
        if (!file.isDirectory()) {
            MediaScannerConnection.scanFile(this, new String[] {file.getPath()}, null, null);
            return;
        }
        File[] inside = file.listFiles();
        if (inside != null) for (File f : inside) register(f);
    }

    private void show(final File file, boolean folder) {
        if (folder) {
            open(new Intent(DownloadManager.ACTION_VIEW_DOWNLOADS));
            return;
        }
        MediaScannerConnection.scanFile(this, new String[] {file.getPath()}, null, new MediaScannerConnection.OnScanCompletedListener() {
            @Override
            public void onScanCompleted(String path, final Uri uri) {
                main.post(new Runnable() {
                    @Override
                    public void run() {
                        if (uri == null) {
                            open(new Intent(DownloadManager.ACTION_VIEW_DOWNLOADS));
                            return;
                        }
                        String type = getContentResolver().getType(uri);
                        // An app is never offered for installation from here.
                        if ("application/vnd.android.package-archive".equals(type)) open(new Intent(DownloadManager.ACTION_VIEW_DOWNLOADS));
                        else open(new Intent(Intent.ACTION_VIEW).setDataAndType(uri, type).addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION));
                    }
                });
            }
        });
    }

    private void open(Intent intent) {
        Context from = MainActivity.instance != null ? MainActivity.instance : this;
        if (from == this) intent.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK);
        try {
            from.startActivity(intent);
        } catch (ActivityNotFoundException | SecurityException e) {
            Toast.makeText(this, R.string.nothing_to_open, Toast.LENGTH_LONG).show();
        }
    }

    // ---- notifications

    private Notification permanent() {
        PendingIntent window = PendingIntent.getActivity(this, 0, new Intent(this, MainActivity.class), Newer.IMMUTABLE);
        PendingIntent clip = PendingIntent.getActivity(this, 1,
                new Intent(this, ClipActivity.class).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK), Newer.IMMUTABLE);
        PendingIntent quit = PendingIntent.getService(this, 2, new Intent(this, TekaDropService.class).setAction(QUIT), Newer.IMMUTABLE);
        return Newer.notification(this, RUNNING)
                .setSmallIcon(R.drawable.notification)
                .setContentTitle("TekaDrop")
                .setContentText(getString(R.string.running))
                .setContentIntent(window)
                .setOngoing(true)
                .setShowWhen(false)
                .addAction(new Notification.Action.Builder(null, getString(R.string.send_clipboard), clip).build())
                .addAction(new Notification.Action.Builder(null, getString(R.string.quit), quit).build())
                .build();
    }

    private void notifyNews(String kind, String text) {
        if (MainActivity.visible) return;
        String page = "message".equals(kind) ? "inbox" : "transfer";
        Intent window = new Intent(this, MainActivity.class).putExtra(MainActivity.PAGE, page).setAction("news." + page);
        PendingIntent open = PendingIntent.getActivity(this, 3, window, PendingIntent.FLAG_UPDATE_CURRENT | Newer.IMMUTABLE);
        Notification news = Newer.notification(this, NEWS)
                .setSmallIcon(R.drawable.notification)
                .setContentTitle("TekaDrop")
                .setContentText(text)
                .setStyle(new Notification.BigTextStyle().bigText(text))
                .setContentIntent(open)
                .setAutoCancel(true)
                .build();
        ((NotificationManager) getSystemService(NOTIFICATION_SERVICE)).notify(nextNotification++, news);
    }
}
