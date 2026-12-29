package android.net;

import java.io.FileDescriptor;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.nio.channels.SocketChannel;

public class LocalSocket {
    private final SocketChannel channel;

    LocalSocket(SocketChannel channel) { this.channel = channel; }

    public Credentials getPeerCredentials() { return new Credentials(); }

    // Not Channels.newInputStream: a waiting read there would block writing.
    public InputStream getInputStream() {
        return new InputStream() {
            @Override public int read() { throw new UnsupportedOperationException(); }

            @Override public int read(byte[] to, int at, int length) throws IOException {
                return channel.read(java.nio.ByteBuffer.wrap(to, at, length));
            }
        };
    }

    public OutputStream getOutputStream() {
        return new OutputStream() {
            @Override public void write(int b) { throw new UnsupportedOperationException(); }

            @Override public void write(byte[] from, int at, int length) throws IOException {
                java.nio.ByteBuffer data = java.nio.ByteBuffer.wrap(from, at, length);
                while (data.hasRemaining()) channel.write(data);
            }
        };
    }

    public void setFileDescriptorsForSend(FileDescriptor[] files) {
        if (files != null) throw new UnsupportedOperationException("relay.py tests this part");
    }

    public void shutdownInput() throws IOException { channel.shutdownInput(); }

    public void shutdownOutput() throws IOException { channel.shutdownOutput(); }

    public void close() throws IOException { channel.close(); }

    public static class Credentials { public int getUid() { return 1; } }
}
