package app.tekadrop.phone;

import android.content.Context;
import java.io.File;
import java.nio.file.Files;
import java.util.concurrent.LinkedBlockingQueue;
import java.util.concurrent.TimeUnit;
import org.json.JSONObject;

/** Runs the real Engine.java with the real engine on a computer. The android.* classes here are small stand-ins. */
public final class EngineTest {
    static final LinkedBlockingQueue<String> lines = new LinkedBlockingQueue<>();

    static String wait(String part) throws Exception {
        long end = System.currentTimeMillis() + 15_000;
        while (System.currentTimeMillis() < end) {
            String line = lines.poll(200, TimeUnit.MILLISECONDS);
            if (line != null && line.contains(part)) return line;
        }
        throw new AssertionError("never came: " + part);
    }

    static ProcessHandle program() {
        return ProcessHandle.current().children().filter(p -> p.info().command().orElse("").endsWith("libtekadrop.so")).findFirst().orElse(null);
    }

    static void check(boolean good, String what) {
        if (!good) throw new AssertionError(what);
        System.out.println("ok   " + what);
    }

    public static void main(String[] args) throws Exception {
        File root = Files.createTempDirectory("tekadrop-java").toFile();
        Files.writeString(Engine.interfaces(new Context(root, "")).toPath(), "");
        Engine.Listener listener = new Engine.Listener() {
            @Override public void onLine(String line) { lines.add(line); }

            @Override public void onGivenUp() { lines.add("given up"); }
        };
        Engine engine = new Engine(new Context(root, args[0]), listener);
        engine.start();
        // Before the engine is there, as the interface does it.
        engine.send("{\"id\":1,\"cmd\":\"app_info\",\"args\":{}}");
        JSONObject info = new JSONObject(wait("\"id\":1,").replaceFirst("^[^{]*", "")).getJSONObject("ok");
        check(info.getJSONObject("system").toString().contains("samsung SM-A155F"), "an early question is answered, with the name of the phone");
        engine.send("{\"id\":2,\"cmd\":\"inbox_add\",\"args\":{\"body\":\"é 日本 \\\"x\\\"\",\"snippet\":false,\"tags\":[]}}");
        check(wait("\"id\":2,").contains("é 日本"), "text of every kind comes back unchanged");

        ProcessHandle first = program();
        first.destroyForcibly();
        wait("\"shell\":\"ready\"");
        check(program().pid() != first.pid() && engine.ready(), "after a crash it is started again");
        engine.command("shell_network", new JSONObject());
        wait("\"ok\":null");
        check(true, "and answers");

        ProcessHandle last = program();
        long began = System.currentTimeMillis();
        engine.stop();
        last.onExit().get(10, TimeUnit.SECONDS);
        check(System.currentTimeMillis() - began < 2400, "it ends by itself when the app does");
        Thread.sleep(3000);
        check(program() == null, "and stays away");

        Engine broken = new Engine(new Context(root, "/nowhere"), listener);
        broken.start();
        wait("given up");
        check(true, "a phone that cannot run it is told so");
        broken.stop();
        System.exit(0);
    }
}
