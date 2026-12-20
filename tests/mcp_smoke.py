"""Run an isolated JSON-RPC round trip using the built Tauris host and MCP binaries."""
import http.client
import json
import os
from pathlib import Path
from queue import Queue
import socket
import subprocess
import tempfile
import threading
import time

BIN = Path(os.environ.get("TAURIS_TEST_BIN", Path(__file__).resolve().parents[1] / "src-tauri" / "target" / "debug"))
SUFFIX = ".exe" if os.name == "nt" else ""


def ui(port, action, **args):
    connection = http.client.HTTPConnection("127.0.0.1", port, timeout=5)
    try:
        connection.request("POST", "/api", json.dumps({"action": action, "args": args}), {
            "Content-Type": "application/json", "X-Tauris": "1",
            "Origin": f"http://127.0.0.1:{port}",
        })
        reply = json.load(connection.getresponse())
        assert "error" not in reply, reply
        return reply["result"]
    finally:
        connection.close()


class Client:
    def __init__(self, proc):
        self.out = proc.stdin
        self.replies = Queue()
        self.serial = 0

        def drain():
            for line in proc.stdout:
                self.replies.put(line)
            self.replies.put(None)
        threading.Thread(target=drain, daemon=True).start()

    def send(self, method, params, notification=False):
        msg = {"jsonrpc": "2.0", "method": method, "params": params}
        if not notification:
            self.serial += 1
            msg["id"] = self.serial
        self.out.write(json.dumps(msg) + "\n")
        self.out.flush()
        if notification:
            return
        while True:
            line = self.replies.get(timeout=10)
            assert line, "MCP process closed"
            reply = json.loads(line)
            if "id" in reply:
                assert reply["id"] == self.serial, reply
                return reply

    def call(self, name, fails=False, **args):
        result = self.send("tools/call", {"name": name, "arguments": args})
        if fails:
            assert "error" in result or result["result"].get("isError"), result
            return
        assert "error" not in result and not result["result"].get("isError"), result
        return result["result"]["structuredContent"]


def exercise(proc, port):
    client = Client(proc)
    hello = client.send("initialize", {
        "protocolVersion": "2025-11-25", "capabilities": {},
        "clientInfo": {"name": "Tauris smoke", "version": "1.0"},
    })
    assert hello["result"]["serverInfo"]["name"] == "tauris", hello
    client.send("notifications/initialized", {}, notification=True)
    tools = client.send("tools/list", {})["result"]["tools"]
    advertised = {tool["name"] for tool in tools}
    writes = {tool["name"] for tool in tools if not tool["annotations"]["readOnlyHint"]}
    assert writes == {"create_deadline", "update_deadline", "save_research_note",
                      "propose_document_edit", "schedule_work_session"}, tools
    assert not advertised.intersection({"save_document", "read_file", "set_preferences"})
    call = client.call
    call("get_context", fails=True)
    ui(port, "set_preferences", operation_id="enable", assistant=True)
    assert call("get_context")["timezone"]
    call("set_preferences", fails=True, assistant=True, operation_id="admin")

    task = dict(operation_id="create", title="Economics", timezone="Europe/London",
                due_local="2099-08-25T15:00", reminders=[{"before_minutes": 60}])
    saved = call("create_deadline", **task)
    assert call("create_deadline", **task) == saved
    call("create_deadline", fails=True, **{**task, "title": "Unrelated"})
    assert len(call("list_deadlines")["items"]) == 1
    key = saved["id"]
    assert saved["workspace_url"].endswith(key)
    assert call("get_deadline", id=key)["document_id"] == key
    call("update_deadline", fails=True, id=key, revision=saved["revision"],
         operation_id="trash", status="trashed")
    moved = call("update_deadline", id=key, revision=saved["revision"],
                 operation_id="move", due_local="2099-09-25T15:00")
    assert moved["reminders"] == task["reminders"]
    assert len(call("list_reminders")["items"]) == 1
    assert not call("list_reminders", deadline_id="missing")["items"]
    call("schedule_work_session", operation_id="work", deadline_id=key,
         start="2099-09-24T08:00:00Z", end="2099-09-24T10:00:00Z")
    sessions = call("list_work_sessions", **{"from": "2099-09-23", "to": "2099-09-25"})
    assert sessions["items"][0]["deadline_id"] == key

    doc = call("read_document", deadline_id=key)
    outline = call("read_document", deadline_id=key, outline_only=True)
    assert "content" not in outline
    block = outline["outline"][0]["id"]
    assert call("read_document", deadline_id=key, block_ids=[block])["content"] == doc["content"]
    note = call("save_research_note", operation_id="note", deadline_id=key,
                title="Inflation", quote="A saved excerpt.", url="https://example.org/")
    assert note["actor"] == "assistant"
    evidence = note["evidence_id"]
    assert call("get_evidence", evidence_id=evidence)["quote"] == note["quote"]
    assert call("search_research", deadline_id=key)["items"][0]["id"] == note["id"]
    assert call("search_workspace", query="Inflation")["items"]
    proposal = call("propose_document_edit", operation_id="propose", deadline_id=key,
                    revision=doc["revision"], mode="append", text=f"Example [[{evidence}]]")
    assert call("read_document", deadline_id=key)["revision"] == doc["revision"]
    call("review_suggestion", fails=True, deadline_id=key, id=proposal["id"], accept=True)
    ui(port, "review_suggestion", operation_id="accept", deadline_id=key, id=proposal["id"], accept=True)
    trail = call("get_research_trail", deadline_id=key)
    assert trail["citations"][0]["evidence_id"] == evidence
    call("propose_document_edit", fails=True, operation_id="stale", deadline_id=key,
         revision=doc["revision"], mode="append", text="Stale")
    second = call("create_deadline", title="Budget", operation_id="second", due_local="2099-12-08")
    page = call("list_deadlines", limit=1)
    assert page["next_offset"] == 1 and page["items"] == [ui(port, "get_deadline", id=key)]
    page = call("list_deadlines", limit=1, offset=page["next_offset"])
    assert page["next_offset"] is None and page["items"][0]["id"] == second["id"]
    ui(port, "set_preferences", operation_id="disable", assistant=False)
    call("get_context", fails=True)
    print(f"MCP smoke passed ({len(tools)} tools, private workspace, write replay, citation review, disconnect).")


def main():
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        port = sock.getsockname()[1]
    with tempfile.TemporaryDirectory(prefix="mcp-test-", dir=BIN) as directory:
        env = dict(os.environ, TAURIS_DATA_DIR=directory, TAURIS_PORT=str(port), TAURIS_BACKUP_DIR="")
        with subprocess.Popen([BIN / f"tauris-web{SUFFIX}"], env=env) as host:
            try:
                for _ in range(100):
                    assert host.poll() is None, "Host exited during startup"
                    try:
                        ui(port, "get_context")
                        break
                    except ConnectionRefusedError:
                        time.sleep(.1)
                else:
                    raise TimeoutError("Tauris did not start")
                with subprocess.Popen([BIN / f"tauris-mcp{SUFFIX}"], env=env, stdin=subprocess.PIPE,
                                      stdout=subprocess.PIPE, text=True, encoding="utf-8") as proc:
                    try:
                        exercise(proc, port)
                    finally:
                        proc.stdin.close()
                        try:
                            proc.wait(timeout=3)
                        except subprocess.TimeoutExpired:
                            proc.kill()
            finally:
                host.terminate()


if __name__ == "__main__":
    main()
