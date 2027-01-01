"""Assertions for the editor's LSP wire protocol, used only in the test binary."""
import json
import sys


def receive():
    length = None
    while (line := sys.stdin.buffer.readline()) != b"\r\n":
        assert line, "EOF"
        if line.lower().startswith(b"content-length:"):
            length = int(line.split(b":")[1])
    assert 0 < length <= 100_000
    return json.loads(sys.stdin.buffer.read(length))


def send(**payload):
    packet = json.dumps(dict(jsonrpc="2.0", **payload)).encode()
    sys.stdout.buffer.write(f"Content-Length: {len(packet)}\r\n\r\n".encode() + packet)
    sys.stdout.buffer.flush()


def expect(method):
    data = receive()
    assert data["method"] == method, data
    return data


def request(method, **params):
    send(id="test", method=method, params=params)
    assert receive() == dict(jsonrpc="2.0", id="test", result=None)


def progress(token, kind, **params):
    send(method="$/progress", params=dict(token=token, value=dict(kind=kind, **params)))


init = expect("initialize")
options = init["params"]
assert len(options["workspaceFolders"]) == 2
assert options["capabilities"]["workspace"]["fileOperations"]["didRename"]
filters = dict(filters=[dict(pattern=dict(glob="**/*.rs", options=dict(ignoreCase=True)))])
send(id=init["id"], result=dict(capabilities=dict(textDocumentSync=2,
     workspace=dict(fileOperations=dict(didCreate=filters, didRename=filters)))))
expect("initialized")
expect("textDocument/didOpen")
method = "workspace/didDeleteFiles"
request("client/registerCapability", registrations=[dict(id="d", method=method, registerOptions=filters)])
for token in [7, "7"]:
    request("window/workDoneProgress/create", token=token)
    progress(token, "begin", title="Index " + str(token), cancellable=isinstance(token, int))
progress(7, "report", percentage=33, message="one")
created, = expect("workspace/didCreateFiles")["params"]["files"]
assert created["uri"].endswith("/other/file%20with%20spaces.RS")
move, = expect("workspace/didRenameFiles")["params"]["files"]
assert move["oldUri"] == created["uri"] and move["newUri"].endswith("/other/moved.rs")
removed, = expect(method)["params"]["files"]
assert removed["uri"] == move["newUri"]
assert expect("window/workDoneProgress/cancel")["params"] == {"token": 7}
request("client/unregisterCapability", unregisterations=[dict(id="d", method=method)])
progress(7, "end", message="Stopped")
progress("7", "end", message="All file events received")
expect("textDocument/didClose")
send(id=expect("shutdown")["id"], result=None)
expect("exit")
