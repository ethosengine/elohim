"""K7 conformance oracle. Only the parent supplies expected byte addresses."""
import http.client
import json
import os
import socket
import subprocess
import sys
import time

binary, address, absent = sys.argv[1:]
content = b"Elohim K7\x00storage\xff\n"


def request(verb, path, body=None):
    connection = http.client.HTTPConnection("127.0.0.1", port, timeout=5)
    try:
        connection.request(verb, path, body)
        reply = connection.getresponse()
        return reply.status, reply.read(1048576)
    finally:
        connection.close()


def require(condition, name):
    if not condition:
        raise RuntimeError(name)


for first in (True, False):
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        port = sock.getsockname()[1]
    child = subprocess.Popen([binary, "--no-import", "--storage-dir", os.getcwd(),
                              "--http-port", str(port)], stdout=subprocess.DEVNULL)
    try:
        deadline = time.monotonic() + 45
        while True:
            require(child.poll() is None and time.monotonic() < deadline, "startup")
            try:
                status, data = request("GET", "/health")
                if status == 200 and isinstance(json.loads(data), dict):
                    break
            except OSError:
                pass
            time.sleep(0.2)
        path = "/blob/" + address
        require(request("GET", "/blob/" + absent)[0] == 404, "missing")
        if first:
            require(request("GET", path)[0] == 404, "empty")
            require(request("PUT", path, content)[0] in (200, 201), "put")
        require(request("GET", path) == (200, content), "integrity or persistence")
        require(child.poll() is None, "premature exit")
    finally:
        child.terminate()
        try:
            child.wait(5)
        except subprocess.TimeoutExpired:
            child.kill()
            child.wait()
