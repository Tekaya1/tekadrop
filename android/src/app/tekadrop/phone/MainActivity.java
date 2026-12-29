package app.tekadrop.phone;

import android.Manifest;
import android.app.Activity;
import android.content.ClipData;
import android.content.ContentResolver;
import android.content.Intent;
import android.content.pm.PackageManager;
import android.database.Cursor;
import android.net.Uri;
import android.os.Build;
import android.os.Bundle;
import android.os.ParcelFileDescriptor;
import android.provider.OpenableColumns;
import android.system.ErrnoException;
import android.system.Os;
import android.system.OsConstants;
import android.util.Log;
import android.view.View;
import android.webkit.JavascriptInterface;
import android.webkit.PermissionRequest;
import android.webkit.RenderProcessGoneDetail;
import android.webkit.ValueCallback;
import android.webkit.WebChromeClient;
import android.webkit.WebResourceRequest;
import android.webkit.WebResourceResponse;
import android.webkit.WebSettings;
import android.webkit.WebView;
import android.webkit.WebViewClient;
import android.widget.Toast;
import java.io.ByteArrayInputStream;
import java.io.File;
import java.io.FileOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.util.ArrayList;
import java.util.Collections;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import java.util.UUID;
import org.json.JSONException;
import org.json.JSONObject;

/** The window: shows the interface of TekaDrop and connects it to the engine and to Android. */
public final class MainActivity extends Activity {
    static final String PAGE = "page";
    private static final String TAG = "TekaDrop";
    private static final String HOME = "https://localhost/";
    private static final String POLICY = "default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline'; "
            + "img-src 'self' data:; font-src 'self'; connect-src 'none'; object-src 'none'; base-uri 'none'; form-action 'none'; frame-src 'none'";
    private static final int PICK = 1, PERMISSIONS = 2, CAMERA = 3, PICK_FOLDER = 4;

    static MainActivity instance;
    static volatile boolean visible;

    private WebView web;
    /** The interface has started and listens. */
    private boolean listening;
    private final List<String> later = new ArrayList<>();
    private final List<String> beforeEngine = new ArrayList<>();
    private long picking = -1;
    private PermissionRequest camera;

    @Override
    protected void onCreate(Bundle state) {
        super.onCreate(state);
        instance = this;
        showInterface();
        TekaDropService.start(this);
        askForPermissions();
        // After a rotation, or from the list of recent apps, the same intent comes again; it was handled.
        boolean again = (getIntent().getFlags() & Intent.FLAG_ACTIVITY_LAUNCHED_FROM_HISTORY) != 0;
        if (state == null && !again) handle(getIntent());
    }

    private void showInterface() {
        listening = false;
        web = new WebView(this);
        web.setBackgroundColor(getColor(R.color.window));
        WebSettings settings = web.getSettings();
        settings.setJavaScriptEnabled(true);
        settings.setAllowFileAccess(false);
        settings.setAllowContentAccess(false);
        settings.setMediaPlaybackRequiresUserGesture(false);
        settings.setSupportZoom(false);
        web.setOverScrollMode(View.OVER_SCROLL_NEVER);
        web.addJavascriptInterface(new Bridge(), "TekaDropPhone");
        web.setWebViewClient(new Pages());
        web.setWebChromeClient(new WebChromeClient() {
            @Override
            public void onPermissionRequest(PermissionRequest request) {
                allowCamera(request);
            }
        });
        setContentView(web);
        web.loadUrl(HOME + "index.html");
    }

    /** Serves the interface from the app itself. Nothing is ever loaded from the internet. */
    private final class Pages extends WebViewClient {
        @Override
        public WebResourceResponse shouldInterceptRequest(WebView view, WebResourceRequest request) {
            Uri url = request.getUrl();
            String path = url.getPath();
            if (url.toString().startsWith(HOME) && path != null && !path.contains("..")) {
                try {
                    Map<String, String> headers = new HashMap<>();
                    headers.put("Content-Security-Policy", POLICY);
                    headers.put("Cache-Control", "no-store");
                    return new WebResourceResponse(type(path), "utf-8", 200, "OK", headers, getAssets().open("ui" + path));
                } catch (IOException e) {
                    Log.w(TAG, "missing in the app: " + path);
                }
            }
            return new WebResourceResponse("text/plain", "utf-8", 404, "Not found", Collections.<String, String>emptyMap(), new ByteArrayInputStream(new byte[0]));
        }

        @Override
        @SuppressWarnings("deprecation")
        public boolean shouldOverrideUrlLoading(WebView view, String url) {
            return true;
        }

        /** Android ended the page to save memory. Without this the whole app would end, transfers included. */
        public boolean onRenderProcessGone(WebView view, RenderProcessGoneDetail detail) {
            view.destroy();
            showInterface();
            return true;
        }
    }

    private static String type(String path) {
        if (path.endsWith(".html")) return "text/html";
        if (path.endsWith(".js")) return "text/javascript";
        if (path.endsWith(".css")) return "text/css";
        if (path.endsWith(".woff2")) return "font/woff2";
        return "application/octet-stream";
    }

    // ---- interface and engine

    private final class Bridge {
        /** Called by the interface, on a thread of its own. */
        @JavascriptInterface
        public void call(final String message) {
            runOnUiThread(new Runnable() {
                @Override
                public void run() {
                    fromInterface(message);
                }
            });
        }
    }

    private void fromInterface(String message) {
        if (!listening) {
            listening = true;
            for (String line : later) deliver(line);
            later.clear();
        }
        try {
            JSONObject request = new JSONObject(message);
            long id = request.getLong("id");
            String cmd = request.getString("cmd");
            if (cmd.startsWith("shell_")) {
                fail(id, "invalid");
                return;
            }
            switch (cmd) {
                case "outbox_pick":
                    pick(id, request.getJSONObject("args").optBoolean("folders"));
                    return;
                case "clipboard_save_current":
                    String text = TekaDropService.clipboardText(this);
                    Uri picture = text == null ? TekaDropService.clipboardPicture(this) : null;
                    if (picture != null && TekaDropService.instance != null) {
                        TekaDropService.instance.sendPicture(picture, new JSONObject().put("id", id)
                                .put("cmd", "shell_save_picture").put("args", new JSONObject()));
                    } else if (text == null) fail(id, "empty");
                    else toEngine(new JSONObject().put("id", id).put("cmd", "shell_save_clipboard")
                            .put("args", new JSONObject().put("text", text)).toString());
                    return;
                case "download_dir_open":
                    startActivity(new Intent(android.app.DownloadManager.ACTION_VIEW_DOWNLOADS));
                    answer(id, JSONObject.NULL);
                    return;
                case "app_quit":
                case "app_ask_quit":
                    if (TekaDropService.instance != null) TekaDropService.instance.quit();
                    return;
                default:
                    toEngine(message);
            }
        } catch (JSONException e) {
            Log.w(TAG, "a message from the interface was not understood");
        } catch (android.content.ActivityNotFoundException e) {
            Toast.makeText(this, R.string.nothing_to_open, Toast.LENGTH_LONG).show();
        }
    }

    private void toEngine(String message) {
        TekaDropService service = TekaDropService.instance;
        if (service != null) service.send(message);
        else beforeEngine.add(message);
    }

    void engineReady() {
        for (String message : beforeEngine) TekaDropService.instance.send(message);
        beforeEngine.clear();
    }

    private void answer(long id, Object value) {
        try {
            deliver(new JSONObject().put("id", id).put("ok", value).toString());
        } catch (JSONException e) {
            throw new IllegalStateException(e);
        }
    }

    void cancelled(long id) {
        if (id > 0) fail(id, "pictureLarge");
    }

    private void fail(long id, String code) {
        try {
            deliver(new JSONObject().put("id", id).put("error", new JSONObject().put("code", code)).toString());
        } catch (JSONException e) {
            throw new IllegalStateException(e);
        }
    }

    private void event(String name, Object payload) {
        try {
            String line = new JSONObject().put("event", name).put("payload", payload).toString();
            if (listening) deliver(line);
            else later.add(line);
        } catch (JSONException e) {
            throw new IllegalStateException(e);
        }
    }

    /** Hands a JSON message to the interface. JSON is valid JavaScript, so it can stand there as it is. */
    void deliver(String line) {
        web.evaluateJavascript("window.__tekadrop&&window.__tekadrop(" + line + ")", null);
    }

    void applyLook() {
        boolean dark = TekaDropService.instance == null || TekaDropService.instance.dark;
        int bar = dark ? getColor(R.color.bar) : 0xFFE4E9F4;
        getWindow().setStatusBarColor(bar);
        // Dark symbols in the lower bar exist since Android 8; the number stands for them.
        int light = View.SYSTEM_UI_FLAG_LIGHT_STATUS_BAR | 0x10;
        getWindow().setNavigationBarColor(bar);
        getWindow().getDecorView().setSystemUiVisibility(dark ? 0 : light);
    }

    // ---- files

    private void pick(long id, boolean folder) {
        if (picking >= 0) answer(picking, false);
        picking = id;
        if (folder) {
            startActivityForResult(new Intent(Intent.ACTION_OPEN_DOCUMENT_TREE)
                    .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION | Intent.FLAG_GRANT_PERSISTABLE_URI_PERMISSION), PICK_FOLDER);
            return;
        }
        startActivityForResult(new Intent(Intent.ACTION_OPEN_DOCUMENT)
                .addCategory(Intent.CATEGORY_OPENABLE)
                .setType("*/*")
                .putExtra(Intent.EXTRA_ALLOW_MULTIPLE, true), PICK);
    }

    @Override
    protected void onActivityResult(int request, int result, Intent data) {
        if ((request != PICK && request != PICK_FOLDER) || picking < 0) return;
        final long id = picking;
        picking = -1;
        final List<Uri> uris = new ArrayList<>();
        if (result == RESULT_OK && data != null) {
            ClipData many = data.getClipData();
            if (many != null) for (int i = 0; i < many.getItemCount(); i++) uris.add(many.getItemAt(i).getUri());
            else if (data.getData() != null) uris.add(data.getData());
        }
        if (uris.isEmpty()) answer(id, false);
        else hand(request == PICK_FOLDER, uris, new Runnable() {
            @Override
            public void run() {
                answer(id, true);
            }
        });
    }

    /** Hands files to the engine, away from the main thread: they may have to be fetched first. */
    private void hand(final boolean folders, final List<Uri> uris, final Runnable done) {
        new Thread("files") {
            @Override
            public void run() {
                boolean all = true;
                for (Uri uri : uris) {
                    try {
                        if (folders) Folders.send(MainActivity.this, uri, waitForEngine());
                        else handOne(uri);
                    } catch (IOException | RuntimeException | ErrnoException | JSONException e) {
                        Log.w(TAG, "a file could not be read", e);
                        all = false;
                    }
                }
                final boolean complete = all;
                runOnUiThread(new Runnable() {
                    @Override
                    public void run() {
                        if (!complete) Toast.makeText(MainActivity.this, R.string.unreadable, Toast.LENGTH_LONG).show();
                        done.run();
                    }
                });
            }
        }.start();
    }

    private void handOne(Uri uri) throws IOException, ErrnoException {
        // Another app must not make TekaDrop send its own private files.
        if (!ContentResolver.SCHEME_CONTENT.equals(uri.getScheme())) throw new IOException("not a shared file");
        Engine engine = waitForEngine();
        String name = name(uri);
        try (ParcelFileDescriptor file = getContentResolver().openFileDescriptor(uri, "r")) {
            if (file == null) throw new IOException("no file");
            if (OsConstants.S_ISREG(Os.fstat(file.getFileDescriptor()).st_mode)) {
                // The engine gets the open file and reads it directly, also a very large one.
                if (!engine.command("shell_add_file", new JSONObject().put("name", name), file.getFileDescriptor())) {
                    throw new IOException("the engine is not there");
                }
                return;
            }
        } catch (JSONException e) {
            throw new IOException(e);
        }
        // From an online store, for example: there is no real file, so make one.
        File folder = new File(TekaDropService.copies(this), UUID.randomUUID().toString());
        if (!folder.mkdirs()) throw new IOException("no room for a copy");
        File copy = new File(folder, name.replace('/', '_'));
        try (InputStream in = getContentResolver().openInputStream(uri); OutputStream out = new FileOutputStream(copy)) {
            if (in == null) throw new IOException("no content");
            byte[] buffer = new byte[1 << 16];
            int n;
            while ((n = in.read(buffer)) > 0) out.write(buffer, 0, n);
        }
        try {
            engine.command("shell_add_path", new JSONObject().put("path", copy.getPath()));
        } catch (JSONException e) {
            throw new IOException(e);
        }
    }

    /** Files can come from the share button before the engine has started. */
    private static Engine waitForEngine() throws IOException {
        for (int i = 0; i < 100; i++) {
            TekaDropService service = TekaDropService.instance;
            if (service != null && service.engine().ready()) return service.engine();
            try {
                Thread.sleep(100);
            } catch (InterruptedException e) {
                break;
            }
        }
        throw new IOException("the engine is not there");
    }

    private String name(Uri uri) {
        try (Cursor c = getContentResolver().query(uri, new String[] {OpenableColumns.DISPLAY_NAME}, null, null, null)) {
            if (c != null && c.moveToFirst() && c.getString(0) != null) return c.getString(0);
        } catch (RuntimeException e) {
            Log.w(TAG, "a file has no name", e);
        }
        String last = uri.getLastPathSegment();
        return last == null ? "file" : last;
    }

    // ---- started by other apps

    @Override
    protected void onNewIntent(Intent intent) {
        super.onNewIntent(intent);
        handle(intent);
    }

    @SuppressWarnings("deprecation")
    private void handle(Intent intent) {
        String action = intent.getAction();
        if (intent.getStringExtra(PAGE) != null) event("open-page", intent.getStringExtra(PAGE));
        if (Intent.ACTION_VIEW.equals(action) && intent.getData() != null) {
            event("pair-link", intent.getData().toString());
            return;
        }
        if (!Intent.ACTION_SEND.equals(action) && !Intent.ACTION_SEND_MULTIPLE.equals(action)) return;
        List<Uri> uris = new ArrayList<>();
        if (Intent.ACTION_SEND.equals(action)) {
            Uri one = intent.getParcelableExtra(Intent.EXTRA_STREAM);
            if (one != null) uris.add(one);
        } else {
            ArrayList<Uri> many = intent.getParcelableArrayListExtra(Intent.EXTRA_STREAM);
            if (many != null) uris.addAll(many);
        }
        uris.removeAll(Collections.<Uri>singleton(null));
        if (uris.isEmpty()) {
            CharSequence text = intent.getCharSequenceExtra(Intent.EXTRA_TEXT);
            if (text != null) event("shared-text", text.toString());
            return;
        }
        hand(false, uris, new Runnable() {
            @Override
            public void run() {
                event("files-dropped", JSONObject.NULL);
            }
        });
    }

    // ---- permissions

    private void askForPermissions() {
        List<String> wanted = new ArrayList<>();
        if (Build.VERSION.SDK_INT >= 33) wanted.add("android.permission.POST_NOTIFICATIONS");
        if (Build.VERSION.SDK_INT <= 29) wanted.add(Manifest.permission.WRITE_EXTERNAL_STORAGE);
        for (int i = wanted.size() - 1; i >= 0; i--) {
            if (checkSelfPermission(wanted.get(i)) == PackageManager.PERMISSION_GRANTED) wanted.remove(i);
        }
        if (!wanted.isEmpty()) requestPermissions(wanted.toArray(new String[0]), PERMISSIONS);
    }

    private void allowCamera(PermissionRequest request) {
        boolean ours = HOME.startsWith(request.getOrigin().toString().replaceAll("/$", ""));
        if (!ours || request.getResources().length != 1 || !PermissionRequest.RESOURCE_VIDEO_CAPTURE.equals(request.getResources()[0])) {
            request.deny();
            return;
        }
        if (checkSelfPermission(Manifest.permission.CAMERA) == PackageManager.PERMISSION_GRANTED) {
            request.grant(request.getResources());
        } else {
            camera = request;
            requestPermissions(new String[] {Manifest.permission.CAMERA}, CAMERA);
        }
    }

    @Override
    public void onRequestPermissionsResult(int code, String[] names, int[] results) {
        if (code != CAMERA || camera == null) return;
        if (results.length > 0 && results[0] == PackageManager.PERMISSION_GRANTED) camera.grant(camera.getResources());
        else camera.deny();
        camera = null;
    }

    // ---- window

    @Override
    protected void onStart() {
        super.onStart();
        visible = true;
        // Android may have ended the service in the meantime.
        if (TekaDropService.instance == null) TekaDropService.start(this);
        else {
            applyLook();
            // Android does not tell when the phone itself becomes the hotspot.
            TekaDropService.instance.lookAtNetworks();
        }
    }

    @Override
    protected void onStop() {
        visible = false;
        super.onStop();
    }

    @Override
    public void onWindowFocusChanged(boolean focused) {
        super.onWindowFocusChanged(focused);
        if (focused && TekaDropService.instance != null) TekaDropService.instance.shareClipboard(false);
    }

    @Override
    @SuppressWarnings("deprecation")
    public void onBackPressed() {
        web.evaluateJavascript("window.__tekadropBack?window.__tekadropBack():false", new ValueCallback<String>() {
            @Override
            public void onReceiveValue(String handled) {
                if (!"true".equals(handled)) moveTaskToBack(true);
            }
        });
    }

    @Override
    protected void onDestroy() {
        if (instance == this) instance = null;
        web.destroy();
        super.onDestroy();
    }
}
