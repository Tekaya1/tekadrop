"""Stands in for Engine.java: starts the phone engine and passes lines on.

Standard input and output carry the same JSON lines as the socket. The line
{"attach": path, "cmd": name, "args": {...}} sends an open file, as Android does.
Files of a chosen folder are opened when the engine asks for them.
Usage: relay.py <folder> <interfaces file> <engine command...>
"""
import json
import os
import socket
import subprocess
import sys
import threading
import uuid

folder, interfaces, *command = sys.argv[1:]
name = "tekadrop-test-" + uuid.uuid4().hex
server = socket.socket(socket.AF_UNIX)
server.bind("\0" + name)
server.listen(1)
env = {
    "TEKADROP_SOCKET": name, "TEKADROP_DATA": folder + "/data", "TEKADROP_DOWNLOADS": folder + "/Download/TekaDrop",
    "TEKADROP_INTERFACES": interfaces, "TEKADROP_NAME": "Galaxy A15", "TEKADROP_OS": "Android 16",
    "TMPDIR": folder, "SQLITE_TMPDIR": folder,
}
engine = subprocess.Popen(command, env=env, cwd=folder, start_new_session=True)
with open(folder + "/engine.pid", "w") as file:
    file.write(str(engine.pid))
link, _ = server.accept()


number = 1 << 40
sending = threading.Lock()


def command(cmd, args, path=None):
    global number
    with sending:
        number += 1
        line = json.dumps({"id": number, "cmd": cmd, "args": args}).encode() + b"\n"
        if path is None:
            link.sendall(line)
            return
        with open(path, "rb") as file:
            socket.send_fds(link, [line], [file.fileno()])


def open_file(message):
    path = message["uri"].removeprefix("content://test")
    command("shell_opened", {"number": message["number"]}, path if os.path.exists(path) else None)


def answers():
    for line in link.makefile("r", encoding="utf-8", newline="\n"):
        if '"open_file"' in line:
            open_file(json.loads(line))
            continue
        sys.stdout.write(line)
        sys.stdout.flush()
    os._exit(0)


threading.Thread(target=answers, daemon=True).start()
for line in sys.stdin:
    message = json.loads(line)
    if "attach" in message:
        command(message["cmd"], message["args"], message["attach"])
    else:
        with sending:
            link.sendall(line.encode())
link.shutdown(socket.SHUT_RDWR)
engine.wait(5)
