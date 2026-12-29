package app.tekadrop.phone;

import android.content.Context;
import android.net.LocalServerSocket;
import android.net.LocalSocket;
import android.os.Build;
import android.os.Environment;
import android.os.Process;
import android.provider.Settings;
import android.util.Log;
import java.io.BufferedReader;
import java.io.File;
import java.io.FileDescriptor;
import java.io.IOException;
import java.io.InputStreamReader;
import java.io.OutputStream;
import java.nio.charset.StandardCharsets;
import java.util.ArrayDeque;
import java.util.Map;
import java.util.UUID;
import org.json.JSONException;
import org.json.JSONObject;

/**
 * Runs the TekaDrop engine, the same as on the computer, as a program of its own and talks to it over a private
 * socket: one JSON message per line. A message can carry an open file.
 */
final class Engine {
    interface Listener {
        /** A line from the engine. Not on the main thread. */
        void onLine(String line);

        /** The engine failed again and again. */
        void onGivenUp();
    }

    private static final String TAG = "TekaDrop";
    private static final int FAILURES_MAX = 4;

    private final Context context;
    private final Listener listener;
    private final String name = "app.tekadrop.phone." + UUID.randomUUID();
    private final ArrayDeque<String> early = new ArrayDeque<>();
    private LocalServerSocket server;
    private LocalSocket socket;
    private java.lang.Process process;
    private volatile boolean stopped;
    private long nextId = 1L << 40;

    Engine(Context context, Listener listener) {
        this.context = context;
        this.listener = listener;
    }

    /** Where the app writes the network addresses, which the engine may not ask for itself. */
    static File interfaces(Context context) {
        return new File(context.getFilesDir(), "interfaces");
    }

    static File data(Context context) {
        return new File(context.getFilesDir(), "tekadrop");
    }

    static File downloads() {
        return new File(Environment.getExternalStoragePublicDirectory(Environment.DIRECTORY_DOWNLOADS), "TekaDrop");
    }

    void start() throws IOException {
        server = new LocalServerSocket(name);
        new Thread("engine socket") {
            @Override
            public void run() {
                listen();
            }
        }.start();
        new Thread("engine process") {
            @Override
            public void run() {
                keepRunning();
            }
        }.start();
    }

    private void keepRunning() {
        int failures = 0;
        while (!stopped) {
            long began = System.currentTimeMillis();
            try {
                ProcessBuilder builder = new ProcessBuilder(context.getApplicationInfo().nativeLibraryDir + "/libtekadrop.so");
                Map<String, String> env = builder.environment();
                env.put("TEKADROP_SOCKET", name);
                env.put("TEKADROP_DATA", data(context).getPath());
                env.put("TEKADROP_DOWNLOADS", downloads().getPath());
                env.put("TEKADROP_INTERFACES", interfaces(context).getPath());
                env.put("TEKADROP_NAME", deviceName());
                env.put("TEKADROP_OS", "Android " + Build.VERSION.RELEASE);
                env.put("TMPDIR", context.getCacheDir().getPath());
                env.put("SQLITE_TMPDIR", context.getCacheDir().getPath());
                builder.directory(context.getFilesDir());
                builder.redirectErrorStream(true);
                builder.redirectOutput(new File("/dev/null"));
                process = builder.start();
                int code = process.waitFor();
                Log.w(TAG, "the engine ended with " + code);
            } catch (IOException e) {
                Log.e(TAG, "the engine could not be started", e);
            } catch (InterruptedException e) {
                return;
            }
            if (stopped) return;
            failures = System.currentTimeMillis() - began > 60_000 ? 1 : failures + 1;
            if (failures >= FAILURES_MAX) {
                listener.onGivenUp();
                return;
            }
            try {
                Thread.sleep(700L * failures);
            } catch (InterruptedException e) {
                return;
            }
        }
    }

    private String deviceName() {
        String own = Settings.Global.getString(context.getContentResolver(), "device_name");
        if (own != null && !own.trim().isEmpty()) return own;
        String maker = Build.MANUFACTURER, model = Build.MODEL;
        return model.toLowerCase().startsWith(maker.toLowerCase()) ? model : maker + " " + model;
    }

    private void listen() {
        while (!stopped) {
            try {
                LocalSocket found = server.accept();
                // Another app could find the name; only our own program may talk.
                if (found.getPeerCredentials().getUid() != Process.myUid()) {
                    found.close();
                    continue;
                }
                synchronized (this) {
                    socket = found;
                    while (!early.isEmpty()) write(early.poll(), null);
                }
                BufferedReader reader = new BufferedReader(new InputStreamReader(found.getInputStream(), StandardCharsets.UTF_8));
                String line;
                while ((line = reader.readLine()) != null) listener.onLine(line);
            } catch (IOException e) {
                if (!stopped) Log.w(TAG, "the connection to the engine ended", e);
            }
            synchronized (this) {
                socket = null;
            }
        }
    }

    private void write(String line, FileDescriptor file) {
        try {
            OutputStream out = socket.getOutputStream();
            if (file != null) socket.setFileDescriptorsForSend(new FileDescriptor[] {file});
            out.write((line + "\n").getBytes(StandardCharsets.UTF_8));
            out.flush();
        } catch (IOException e) {
            Log.w(TAG, "the engine did not take a message", e);
        } finally {
            if (file != null && socket != null) socket.setFileDescriptorsForSend(null);
        }
    }

    synchronized boolean ready() {
        return socket != null;
    }

    /** Passes on a message as it is. What comes before the engine is ready waits. */
    synchronized void send(String line) {
        if (socket != null) write(line, null);
        else if (early.size() < 200) early.add(line);
    }

    /** Sends a command of the app itself; the answer does not matter. */
    void command(String cmd, JSONObject args) {
        send(message(cmd, args));
    }

    /** Sends a command together with an open file. False when the engine is not there. */
    synchronized boolean command(String cmd, JSONObject args, FileDescriptor file) {
        return send(message(cmd, args), file);
    }

    synchronized boolean send(String line, FileDescriptor file) {
        if (socket == null) return false;
        write(line, file);
        return true;
    }

    private synchronized String message(String cmd, JSONObject args) {
        try {
            return new JSONObject().put("id", nextId++).put("cmd", cmd).put("args", args).toString();
        } catch (JSONException e) {
            throw new IllegalStateException(e);
        }
    }

    void stop() {
        stopped = true;
        LocalSocket open;
        synchronized (this) {
            open = socket;
        }
        try {
            // The engine says goodbye to the other devices when this closes.
            if (open != null) {
                open.shutdownOutput();
                open.shutdownInput();
                open.close();
            }
            server.close();
        } catch (IOException e) {
            Log.w(TAG, "closing", e);
        }
        final java.lang.Process running = process;
        new Thread("engine end") {
            @Override
            public void run() {
                try {
                    Thread.sleep(2500);
                } catch (InterruptedException ignored) {
                    // End it now, then.
                }
                if (running != null) running.destroy();
            }
        }.start();
    }
}
