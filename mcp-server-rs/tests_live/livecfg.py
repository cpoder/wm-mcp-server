"""Settings shared by the live suites. Everything comes from the environment:
no server address, account or password is written in the suites.

    WM_IS_URL        Integration Server to test (default http://localhost:5555)
    WM_IS_USER       admin account (default Administrator)
    WM_IS_PASSWORD   its password (required)
    WM_MCP_BIN       wm-mcp-server binary (default: first argument, else ../target/release/wm-mcp-server)
    WM_TEST_KAFKA_TOPICS     command that runs kafka-topics against the test broker,
                             e.g. "docker exec my-kafka /opt/kafka/bin/kafka-topics.sh --bootstrap-server localhost:9092"
    WM_TEST_KAFKA_BOOTSTRAP  the broker address as the IS sees it, e.g. "kafka:19092"
                             (test_streaming.py is skipped when either is missing)

Importing this module also makes the suites' folder the working directory,
so the suites can be started from anywhere.
"""
import base64
import json
import os
import shlex
import sys
import urllib.request

HERE = os.path.dirname(os.path.abspath(__file__))
os.chdir(HERE)
sys.path.insert(0, HERE)

IS_URL = os.environ.get("WM_IS_URL", "http://localhost:5555").rstrip("/")
IS_USER = os.environ.get("WM_IS_USER", "Administrator")
IS_PASSWORD = os.environ.get("WM_IS_PASSWORD")
if not IS_PASSWORD:
    sys.exit("Set WM_IS_PASSWORD (and WM_IS_URL / WM_IS_USER) for the test Integration Server.")
AUTH = "Basic " + base64.b64encode(f"{IS_USER}:{IS_PASSWORD}".encode()).decode()

_arg = sys.argv[1] if len(sys.argv) > 1 and not sys.argv[1].startswith("-") else None
BIN = os.path.abspath(os.environ.get("WM_MCP_BIN") or _arg
                      or os.path.join(HERE, "..", "target", "release", "wm-mcp-server"))

KAFKA_TOPICS = shlex.split(os.environ.get("WM_TEST_KAFKA_TOPICS", ""))
KAFKA_BOOTSTRAP = os.environ.get("WM_TEST_KAFKA_BOOTSTRAP", "")


def is_call(service, body=None, timeout=30):
    """POST /invoke/<service> (path with a slash: "wm.server.ns/getNode") straight to the IS,
    bypassing the MCP server, to check what it did independently."""
    req = urllib.request.Request(f"{IS_URL}/invoke/{service}", data=json.dumps(body or {}).encode(),
                                 method="POST", headers={"Authorization": AUTH, "Accept": "application/json",
                                                         "Content-Type": "application/json"})
    return json.load(urllib.request.urlopen(req, timeout=timeout))
