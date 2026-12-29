package android.net;

import java.io.IOException;
import java.net.StandardProtocolFamily;
import java.net.UnixDomainSocketAddress;
import java.nio.channels.ServerSocketChannel;
import java.nio.file.Files;
import java.nio.file.Path;

/** Java itself knows no abstract sockets, so socat passes them on to one with a path. */
public class LocalServerSocket {
    private final ServerSocketChannel server;
    private final Process bridge;

    public LocalServerSocket(String name) throws IOException {
        Path path = Files.createTempDirectory("tekadrop-socket").resolve("s");
        server = ServerSocketChannel.open(StandardProtocolFamily.UNIX).bind(UnixDomainSocketAddress.of(path));
        bridge = new ProcessBuilder("socat", "ABSTRACT-LISTEN:" + name + ",fork", "UNIX-CONNECT:" + path).inheritIO().start();
    }

    public LocalSocket accept() throws IOException { return new LocalSocket(server.accept()); }

    public void close() throws IOException { server.close(); bridge.destroy(); }
}
