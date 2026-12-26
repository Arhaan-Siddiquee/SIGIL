"""Small test BSP peer. The compile request genuinely runs rustc in a temporary project."""
import json
import pathlib
import subprocess
import sys

root = pathlib.Path.cwd()
target = {"uri": root.as_uri() + "#demo"}
reader = sys.stdin.buffer
writer = sys.stdout.buffer

def send(reply):
    body = json.dumps(dict(jsonrpc="2.0", **reply)).encode()
    writer.write(f"Content-Length: {len(body)}\r\n\r\n".encode() + body)
    writer.flush()

initialized = False
while header := reader.readline():
    assert header.startswith(b"Content-Length:")
    assert reader.readline() == b"\r\n"
    packet = json.loads(reader.read(int(header.split(b":")[1])))
    method = packet["method"]
    if method == "build/initialize":
        result = {"displayName": "Rust BSP fixture", "version": "1", "bspVersion": "2.1.0",
                  "capabilities": {"compileProvider": {"languageIds": ["rust"]}}}
    elif method == "build/initialized":
        initialized = True
        continue
    elif method == "workspace/buildTargets":
        assert initialized
        result = {"targets": [{"displayName": "demo", "id": target, "tags": [], "languageIds": ["rust"],
                               "dependencies": [], "capabilities": {"canCompile": True}}]}
    elif method == "buildTarget/compile":
        assert packet["params"]["targets"] == [target]
        process = subprocess.run(["rustc", "--emit=metadata", "main.rs"], capture_output=True, timeout=12)
        result = {"statusCode": 1 if process.returncode == 0 else 2}
    elif method == "build/shutdown":
        result = None
    elif method == "build/exit":
        break
    else:
        raise RuntimeError(method)
    send({"id": packet["id"], "result": result})
