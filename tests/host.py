"""Exercise a real plugin executable with Winc's Content-Length framed JSON-RPC protocol."""
import base64
import binascii
import json
import os
from pathlib import Path
import queue
import threading
import struct
import subprocess
import sys
import tempfile
import time
import zlib

ROOT = Path(__file__).resolve().parents[1]
PROGRAM = ROOT / "plugins/archive-preview/.winc-bin" / ("archive-preview.exe" if os.name == "nt" else "archive-preview")


def png(path, w, h, rgba):
    def chunk(tag, b):
        return struct.pack(">I", len(b)) + tag + b + struct.pack(">I", binascii.crc32(tag+b))
    data = b"".join(b"\0"+rgba[y*w*4:(y+1)*w*4] for y in range(h))
    path.write_bytes(b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">2I5B", w, h, 8, 6, 0, 0, 0))
                     + chunk(b"IDAT", zlib.compress(data, 6)) + chunk(b"IEND", b""))


def click(x, y):
    return [{"type": k, "x": x, "y": y, "button": "left", "clicks": 1} for k in ["down", "up"]]


class Host:
    def __init__(self, program, locale="zh-CN", arch=None):
        argv = [str(program)] if not arch else ["/usr/bin/arch", "-"+arch, str(program)]
        self.proc = subprocess.Popen(argv, stdin=subprocess.PIPE, stdout=subprocess.PIPE, bufsize=0)
        self.buffer = b""
        self.chunks = queue.Queue()
        threading.Thread(target=self.read_pipe, daemon=True).start()
        self.request = 500
        self.tab = 1
        self.history = []
        self.event("initialize", locale=locale, protocol=1, settings={}, appearance={"dark": False})

    def read_pipe(self):
        # Windows select() only accepts sockets, not the plugin's stdout pipe.
        while True:
            chunk = os.read(self.proc.stdout.fileno(), 65536)
            self.chunks.put(chunk)
            if not chunk:
                return

    def write(self, **message):
        b = json.dumps(dict(jsonrpc="2.0", **message), ensure_ascii=False).encode()
        self.proc.stdin.write(b"Content-Length: %d\r\n\r\n" % len(b)+b)

    def event(self, method, **params):
        self.write(method="winc/"+method, params=dict(page="archive", tab=self.tab, **params))

    def receive(self, timeout=5):
        deadline = time.monotonic() + timeout
        while True:
            header, sep, rest = self.buffer.partition(b"\r\n\r\n")
            if sep:
                n = int(header.split(b":")[1])
                if len(rest) >= n:
                    self.buffer = rest[n:]
                    msg = json.loads(rest[:n])
                    if not msg.get("result", {}).get("data"):
                        self.history.append(msg)
                    return msg
            wait = deadline-time.monotonic()
            try:
                block = self.chunks.get(timeout=max(0, wait))
            except queue.Empty:
                raise TimeoutError(self.history[-2:])
            if not block:
                raise EOFError(self.proc.poll())
            self.buffer += block

    def expect(self, method):
        msg = self.receive()
        assert msg.get("method") == "winc/"+method, msg
        return msg

    def open(self, path):
        self.event("pageOpened", path=str(path.resolve()), remote=None)
        node = self.expect("render")["params"]["nodes"][0]
        assert node["id"] == "browser" and node["type"] == "canvas"
        self.expect("redrawCanvas")

    def frame(self, w=1160, h=746, events=None, out=None, scale=1, inline=False):
        self.request += 1
        width, height = round(w*scale), round(h*scale)
        with tempfile.TemporaryDirectory(prefix="winc-view-") as temp:
            target = Path(temp)/"frame"
            target.touch(mode=0o600)
            params = dict(page="archive", tab=self.tab, id="browser", width=width, height=height,
                          initial=True, scale=scale, format="rgbaBase64" if inline else "rgbaFile", events=events or [])
            if not inline:
                params["target"] = dict(token=self.request, path=str(target), remote=None)
            self.write(method="winc/canvasFrame", id=self.request, params=params)
            msg = self.receive()
            while "method" in msg:
                msg = self.receive()
            assert msg.get("id") == self.request and "result" in msg, msg
            r = msg["result"]
            raw = base64.b64decode(r["data"]) if inline else target.read_bytes()
            assert len(raw) == r["width"]*r["height"]*4
            if not inline:
                assert r["bytes"] == len(raw) and r["token"] == self.request
            if out:
                png(Path(out), r["width"], r["height"], raw)
            return raw

    def close(self):
        self.event("pageClosed")
        self.event("exit")
        assert self.proc.wait(timeout=5) == 0


if __name__ == "__main__":
    h = Host(Path(sys.argv[1]).resolve())
    try:
        h.open(Path(sys.argv[2]))
        h.frame(out=ROOT/"build/check.png")
        h.frame(430, 562, out=ROOT/"build/narrow.png")
        h.frame(980, 660, scale=2, out=ROOT/"build/retina.png")
        print("Rendered APK, compact layout and Retina frames")
    finally:
        h.close()
