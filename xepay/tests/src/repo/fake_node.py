# Copyright (c) 2026 Aldianokto
# Distributed under the Apache License, see the accompanying
# file LICENSE or https://www.apache.org/licenses/LICENSE-2.0.

"""A small stand-in for the RPC server of a XEPAY node, for the tests of the clients.

It follows rpc/src/rpc.rs: `POST /` with a JSON body {"method": ..., "params": [...]}; the Authorization
header must be exactly the cookie or the Basic login; the answer is {"ok", "result", "error"} with
HTTP 200, 400 (bad request), 401 (login refused) or 503 (busy), and `Connection: close`.

The test chooses what a method answers (`node.results`) or the raw answer (`node.raw`), and can ask
the server to stall, to cut the connection or to send a huge body.
"""

import json
import threading
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer


class FakeNode(object):
    def __init__(self, cookie="__cookie__:" + "ab" * 32, basic=None):
        self.cookie = cookie
        self.basic = basic              # e.g. "Basic dXNlcjpwYXNz", or None
        self.calls = []                 # (method, params, authorization) of every accepted call
        self.results = {}               # method -> result, or a callable(params) -> result
        self.errors = {}                # method -> error text (answered with ok=false)
        self.raw = None                 # (status, bytes) to send for the next request instead
        self.delay = 0.0                # seconds to wait before answering
        self.cut = False                # close the connection without any answer
        self.huge = 0                   # send a body of this many bytes
        self.requests = []              # (command, path, headers) of every request
        node = self

        class Handler(BaseHTTPRequestHandler):
            protocol_version = "HTTP/1.1"

            def log_message(self, *args):
                pass

            def do_POST(self):
                node.requests.append((self.command, self.path, dict(self.headers)))
                length = int(self.headers.get("Content-Length", "0") or 0)
                body = self.rfile.read(length)
                if node.cut:
                    self.connection.close()
                    return
                if node.delay:
                    time.sleep(node.delay)
                if node.raw is not None:
                    status, data = node.raw
                    return self.send(status, data)
                if node.huge:
                    return self.send(200, b"x" * node.huge)
                auth = self.headers.get("Authorization", "")
                if not (auth == node.cookie or (node.basic is not None and auth == node.basic)):
                    return self.reply(401, False, None, "RPC authentication failed")
                if self.path != "/":
                    return self.reply(400, False, None, "invalid request")
                try:
                    request = json.loads(body.decode("utf-8"))
                    method, params = request["method"], request["params"]
                    if not isinstance(method, str) or not isinstance(params, list):
                        raise ValueError("types")
                except Exception:
                    return self.reply(400, False, None, "invalid request")
                node.calls.append((method, params, auth))
                if method in node.errors:
                    return self.reply(200, False, None, node.errors[method])
                if method in node.results:
                    value = node.results[method]
                    return self.reply(200, True, value(params) if callable(value) else value, "")
                return self.reply(200, False, None, "unknown method")

            def reply(self, status, ok, result, error):
                self.send(status, json.dumps({"ok": ok, "result": result, "error": error}).encode())

            def send(self, status, data):
                self.send_response(status)
                self.send_header("Content-Type", "application/json")
                self.send_header("Content-Length", str(len(data)))
                self.send_header("Connection", "close")
                self.end_headers()
                self.wfile.write(data)
                self.close_connection = True

        class Server(ThreadingHTTPServer):
            def handle_error(self, request, client_address):
                pass  # a client that gave up (timeout test) is not an error here

        self.server = Server(("127.0.0.1", 0), Handler)
        self.server.daemon_threads = True
        self.port = self.server.server_address[1]
        self.address = "127.0.0.1:%d" % self.port
        self.thread = threading.Thread(target=lambda: self.server.serve_forever(poll_interval=0.01), daemon=True)

    def __enter__(self):
        self.thread.start()
        return self

    def __exit__(self, *exc):
        self.server.shutdown()
        self.server.server_close()
        self.thread.join(5)
        return False
