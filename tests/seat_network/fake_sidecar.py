#!/usr/bin/env python3
"""A stand-in for a sidecar, for the seat test only. It answers each external call with the line in a file, by function:
"$FAKE_ANSWER.<port>.<function>" (plain text) if that file exists, else "$FAKE_ANSWER.<function>". At submission, "$FAKE_ANSWER.<port>.<function>.submission" if it exists
holds one answer per line, and the n-th call of that function at submission (counting from 0, since the log was last emptied) gets the n-th line, the last line for any later call. A function with neither gets a 500, and a function other than verify3, legs and verifyFold a 400.
It records each call as "<port> <function> <mode> <body>" in $FAKE_LOG, the body as Canton sent it (up to 300 characters).
Usage: fake_sidecar.py <port>"""
import http.server, os, sys

port = int(sys.argv[1])
FUNCTIONS = {"verify3": "verify3", "legs": "legs", "verifyFold": "verifyFold"}


class Handler(http.server.BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def do_GET(self):   # /api/v1/version: Canton checks it at start-up
        self.send_response(200); self.send_header("content-type", "application/json"); self.end_headers(); self.wfile.write(b"{}")

    def do_POST(self):
        body = self.rfile.read(int(self.headers.get("content-length", 0))).decode()
        # The function name goes into a file name below, so only the three the seat calls are taken, and the name used is the constant.
        function = FUNCTIONS.get(self.headers.get("X-Daml-External-Function-Id"))
        if function is None:
            self.send_response(400); self.end_headers(); self.wfile.write(b"unknown function")
            return
        with open(os.environ["FAKE_LOG"], "a") as log:
            log.write(f"{port} {function} {self.headers.get('X-Daml-External-Mode')} {body[:300]}\n")
        base = os.environ["FAKE_ANSWER"]
        sequence = f"{base}.{port}.{function}.submission"
        if self.headers.get("X-Daml-External-Mode") == "submission" and os.path.exists(sequence):
            asked = sum(1 for line in open(os.environ["FAKE_LOG"]) if line.startswith(f"{port} {function} submission ")) - 1
            lines = open(sequence).read().split("\n")
            lines = [x for x in lines if x.strip()]
            answer = lines[min(asked, len(lines) - 1)].strip()
            self.send_response(200); self.end_headers(); self.wfile.write(answer.encode().hex().encode())
            return
        for name in (f"{base}.{port}.{function}", f"{base}.{function}"):
            if os.path.exists(name):
                answer = open(name).read().strip()
                self.send_response(200); self.end_headers(); self.wfile.write(answer.encode().hex().encode())
                return
        self.send_response(500); self.end_headers(); self.wfile.write(f"no answer for {function}".encode())


http.server.ThreadingHTTPServer(("127.0.0.1", port), Handler).serve_forever()
