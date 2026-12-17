#!/usr/bin/env python3
"""Deterministic JSON-RPC driver for a wm-mcp-server binary over stdio.

Usage (as a library):  from mcpdrv import Server
    with Server("/path/to/wm-mcp-server") as s:
        ok, body = s.call("tool_name", {...})   # body = parsed JSON when possible
"""
import json
import os
import subprocess
import threading


class Server:
    def __init__(self, binary, env=None, timeout=300):
        e = dict(os.environ)
        import livecfg
        e.update({"WM_IS_URL": livecfg.IS_URL, "WM_IS_USER": livecfg.IS_USER, "WM_IS_PASSWORD": livecfg.IS_PASSWORD})
        e.update(env or {})
        self.proc = subprocess.Popen([binary], stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                                     stderr=subprocess.PIPE, env=e, text=True, bufsize=1)
        self.err = []
        threading.Thread(target=lambda: self.err.extend(self.proc.stderr), daemon=True).start()
        self.n = 0
        self.timer = threading.Timer(timeout, self.proc.kill)
        self.timer.start()
        self._rpc("initialize", {"protocolVersion": "2024-11-05", "capabilities": {},
                                 "clientInfo": {"name": "mcpdrv", "version": "1"}})
        self._send({"jsonrpc": "2.0", "method": "notifications/initialized"})

    def _send(self, msg):
        self.proc.stdin.write(json.dumps(msg) + "\n")
        self.proc.stdin.flush()

    def _rpc(self, method, params):
        self.n += 1
        want = self.n
        self._send({"jsonrpc": "2.0", "id": want, "method": method, "params": params})
        while True:
            line = self.proc.stdout.readline()
            if not line:
                raise RuntimeError("server closed: " + "".join(self.err[-20:]))
            try:
                msg = json.loads(line)
            except json.JSONDecodeError:
                continue
            if msg.get("id") == want:
                return msg

    def tools(self):
        return self._rpc("tools/list", {}).get("result", {}).get("tools", [])

    def call(self, tool, args):
        res = self._rpc("tools/call", {"name": tool, "arguments": args})
        if "error" in res:
            return False, res["error"]
        r = res.get("result", {})
        text = "\n".join(c.get("text", "") for c in r.get("content", []) if c.get("type") == "text")
        try:
            body = json.loads(text)
        except Exception:
            body = text
        return not r.get("isError", False), body

    def close(self):
        self.timer.cancel()
        try:
            self.proc.stdin.close()
        except Exception:
            pass
        self.proc.kill()

    def __enter__(self):
        return self

    def __exit__(self, *a):
        self.close()
