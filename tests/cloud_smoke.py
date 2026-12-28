"""Linux loopback smoke test. Uses local D1/KV and Durable Objects, disposable keys and a real tauris-web process."""
import base64
from contextlib import contextmanager
import hashlib
import http.client
import json
import os
from pathlib import Path
import re
import secrets
import signal
import socket
import ssl
import subprocess
import tempfile
import time
from urllib.parse import parse_qs, urlencode, urlsplit
import uuid

from mcp_smoke import BIN, Client, ui

ROOT = Path(__file__).resolve().parents[1]
WRANGLER = str(ROOT / "cloud/node_modules/.bin/wrangler")
OWNER, TOKEN = secrets.token_hex(32), secrets.token_hex(32)


def free_port():
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        return sock.getsockname()[1]


@contextmanager
def server(command, env, port):
    with subprocess.Popen(command, env=env, start_new_session=True) as proc:
        try:
            for _ in range(300):
                assert proc.poll() is None, "Server failed to start"
                try:
                    with socket.create_connection(("127.0.0.1", port), timeout=1):
                        break
                except ConnectionRefusedError:
                    time.sleep(.1)
            else:
                raise TimeoutError("Server did not start")
            yield
        finally:
            if proc.poll() is None:
                os.killpg(proc.pid, signal.SIGTERM)


def desktop_tools(directory):
    # Ask the actual adapter binary, independently of any checked-in MCP schema.
    # Listing tools does not need the local bridge or grant it access.
    env = dict(os.environ, TAURIS_DATA_DIR=str(directory / "inventory"))
    with subprocess.Popen([BIN / "tauris-mcp"], env=env, stdin=subprocess.PIPE,
                          stdout=subprocess.PIPE, text=True, encoding="utf-8") as proc:
        try:
            client = Client(proc)
            client.send("initialize", dict(protocolVersion="2025-11-25", capabilities={},
                                           clientInfo=dict(name="Inventory", version="1")))
            client.send("notifications/initialized", {}, notification=True)
            return client.send("tools/list", {})["result"]["tools"]
        finally:
            proc.stdin.close()
            try:
                proc.wait(timeout=3)
            except subprocess.TimeoutExpired:
                proc.kill()


def connect(port, cert, desktop, *, legacy=False):
    origin = f"https://127.0.0.1:{port}"
    resource = origin + "/mcp"
    redirect = "https://chatgpt.com/connector_platform_oauth_redirect"
    context = ssl.create_default_context(cafile=cert)

    def request(path, payload=None, form=None, denied=False, **headers):
        connection = http.client.HTTPSConnection("127.0.0.1", port, context=context, timeout=45)
        try:
            data = None
            if payload:
                data = json.dumps(payload)
                headers["Content-Type"] = "application/json"
            if form:
                data = urlencode(form)
                headers["Content-Type"] = "application/x-www-form-urlencoded"
            connection.request("POST" if data else "GET", path, data, headers)
            response = connection.getresponse()
            raw = response.read().decode()
            if denied:
                assert response.status in (401, 403), (path, response.status)
                return
            assert response.status in (200, 201, 303), (path.split("?")[0], response.status, raw[:300])
            return raw, response.headers
        finally:
            connection.close()

    registration, _ = request("/register", dict(
        client_name="Smoke", redirect_uris=[redirect], response_types=["code"],
        grant_types=["authorization_code", "refresh_token"], token_endpoint_auth_method="none"))
    client = json.loads(registration)["client_id"]
    verifier = secrets.token_hex(32)
    challenge = base64.urlsafe_b64encode(hashlib.sha256(verifier.encode()).digest()).decode().rstrip("=")
    page, headers = request("/authorize?" + urlencode(dict(
        client_id=client, state="smoke", resource=resource, scope="tauris offline_access",
        response_type="code", redirect_uri=redirect, code_challenge_method="S256", code_challenge=challenge)))
    handle = re.search('name="handle" value="([^"]+)"', page)[1]
    action = re.search('<form method="post" action="([^"]+)"', page)[1]
    assert action == "/authorize?tools=1"
    _, approval = request("/authorize" if legacy else action, form=dict(secret=OWNER, handle=handle, decision="allow"),
                          Origin=origin, Cookie=headers["Set-Cookie"].split(";")[0])
    # Capture the callback locally. No request goes to ChatGPT.
    code = parse_qs(urlsplit(approval["Location"]).query)["code"][0]
    reply, _ = request("/token", form=dict(grant_type="authorization_code", client_id=client,
                       code_verifier=verifier, redirect_uri=redirect, resource=resource, code=code))
    token = json.loads(reply)["access_token"]

    # OAuth and desktop sync are separate capabilities, even on one Worker.
    request("/mcp", dict(jsonrpc="2.0", id=1, method="tools/list", params={}),
            denied=True, Authorization="Bearer " + TOKEN, Accept="application/json, text/event-stream")
    for path in ["/live", "/sync"]:
        request(path, dict(workspace_id=str(uuid.uuid4())), denied=True, Authorization="Bearer " + token)

    def rpc(method, **params):
        raw, _ = request("/mcp", dict(jsonrpc="2.0", id=1, method=method, params=params),
                         Authorization="Bearer " + token, Accept="application/json, text/event-stream")
        return json.loads(raw)

    advertised = rpc("tools/list")["result"]["tools"]
    tools = {tool["name"]: tool for tool in advertised}
    if legacy:
        assert set(tools) == {"get_deadline", "list_deadlines", "list_operations", "create_deadline",
                              "update_deadline", "create_sheet", "propose_document_edit"}
        return rpc
    names = {tool["name"] for tool in desktop}
    assert len(desktop) == len(names) == 41
    assert len(advertised) == len(tools) and tools.keys() == names | {"list_operations"}, names ^ tools.keys()
    for tool in desktop:
        cloud = tools[tool["name"]]
        assert cloud["annotations"]["readOnlyHint"] == tool["annotations"]["readOnlyHint"], cloud
        assert tool["inputSchema"].get("properties", {}).keys() <= cloud["inputSchema"].get("properties", {}).keys(), cloud
    assert tools["import_source"]["_meta"]["openai/fileParams"] == ["file"]
    invoked = set()

    def call(tool, *, fails=False, **args):
        msg = rpc("tools/call", name=tool, arguments=args)
        reply = msg.get("result", {})
        if fails:
            assert "error" in msg or reply.get("isError"), (tool, msg)
            return msg
        assert "error" not in msg and not reply.get("isError"), (tool, msg)
        invoked.add(tool)
        content = reply["content"]
        data = json.loads(next(item["text"] for item in content if item["type"] == "text"))["result"]
        if tool == "read_source_image":
            image = next(item for item in content if item["type"] == "image")
            assert image["mimeType"] == "image/png" and base64.b64decode(image["data"]) == PNG
            assert "data" not in data
        return data

    return call, invoked, names


# One-pixel PNG exercises real binary content without a browser, path or file URL.
PNG = base64.b64decode("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=")
QUOTE = "Annual sales total 125."
SUMMARY = "Sales are measured before expenses."
CELLS = {"A1": {"raw": "Item"}, "B1": {"raw": "Total"}, "A2": {"raw": "Sales"}, "B2": {"raw": "=25*5"}}


def source_fixture(local, project, name, data):
    upload = ui(local, "begin_source_upload", name=name, size=len(data))["upload_id"]
    ui(local, "append_source_chunk", upload_id=upload, offset=0, data=base64.b64encode(data).decode())
    return ui(local, "finish_source_upload", upload_id=upload, project_id=project)["id"]


def wait_applied(call, local, expected):
    for _ in range(180):
        rows = call("list_operations", limit=50)["items"]
        found = {row["operation_id"]: row for row in rows if row["operation_id"] in expected}
        assert all(row["status"] != "conflict" for row in found.values()), found
        if len(found) == len(expected) and all(row["status"] == "applied" for row in found.values()):
            return found
        time.sleep(.25)
    raise AssertionError((expected, found, ui(local, "get_settings")["cloud_status"]))


def offline(call, item, source, doc):
    # Only the Worker is running. Both queued creates and repeated requests
    # must be usable while the desktop, local adapter and tunnel are absent.
    key = item["id"]
    deadline = call("get_deadline", id=key)
    assert "NEVER_SYNC" not in json.dumps(deadline)
    call("read_document", fails=True, deadline_id=key)
    for status in ["trashed", "open"]:
        call("update_deadline", fails=True, operation_id=str(uuid.uuid4()), id=key,
             revision=deadline["revision"], status=status)
    call("set_preferences", fails=True, assistant=True)
    call("save_research_note", fails=True, operation_id=str(uuid.uuid4()), title="Private", body="Denied")
    queued = {}

    def enqueue(action, **args):
        op = str(uuid.uuid4())
        queued[action] = op
        receipt = call(action, operation_id=op, **args)
        assert receipt["status"] == "pending" and receipt["operation_id"] == op
        assert call(action, operation_id=op, **args) == receipt
        return receipt

    created = enqueue("create_deadline", title="Remote", due_local="2099-05-01T10:00",
                      timezone="Asia/Ho_Chi_Minh", reminders=[dict(before_minutes=90)])
    alias = created["deadline_id"]
    pending = call("get_deadline", id=alias)
    assert pending["sync_status"] == "pending" and pending["title"] == "Remote"
    sheet = enqueue("create_sheet", title="Budget", deadline_id=key, cells=CELLS)["sheet_id"]
    enqueue("propose_sheet_edit", id=sheet, revision=1, changes={"B2": "130"})
    enqueue("schedule_work_session", deadline_id=alias,
            start="2099-04-28T08:00:00Z", end="2099-04-28T10:00:00Z")
    enqueue("propose_document_edit", document_id=key, revision=deadline["document_revision"],
            mode="append", text="For local review")
    group = str(uuid.uuid4())
    entity = enqueue("create_entity", group_id=group, kind="topic", name="Revenue", aliases=["Turnover"])["entity_id"]
    assert entity == "pending:" + queued["create_entity"]
    assert call("search_entities", query="Revenue")["items"][0]["id"] == entity
    enqueue("save_research_note", group_id=group, deadline_id=key, title="Annual figures", source_id=source, source_page=1,
            quote=QUOTE, summary=SUMMARY, entity_ids=[entity], tags=["finance"])
    enqueue("tag_entity", kind="source", id=source, entity_id=entity)
    # Put an issue creation and its reply on opposite sides of a 10-op poll.
    issue = enqueue("create_issue", kind="document", file_id=doc["id"], file_revision=doc["revision"],
                    body="Check sales", links=[dict(kind="source", id=source, locator="Page 1")],
                    segments=[dict(block_id="sales", start=10, end=13, quote="150")])["issue_id"]
    enqueue("link_items", from_kind="document", from_id=doc["id"], to_kind="source", to_id=source,
            label="Checks", locator="Page 1")
    enqueue("reply_to_issue", id=issue, revision=1, body="The source gives 125.")
    enqueue("update_deadline", id=key, revision=deadline["revision"], status="completed")
    operations = call("list_operations")["items"]
    assert len(operations) == len(queued) == 12
    for private in [QUOTE, SUMMARY, "For local review", "=25*5", "Check sales", "The source gives 125.", "NEVER_SYNC"]:
        assert private not in json.dumps(operations)
    call("get_operation_status", fails=True, group_id=group, operation_id=queued["create_entity"])
    call("create_entity", fails=True, operation_id=queued["create_entity"], kind="topic", name="Different")
    grouped = json.dumps(call("get_operation_status", group_id=group))
    assert queued["create_entity"] in grouped and queued["save_research_note"] in grouped
    status = call("get_operation_status", operation_id=queued["save_research_note"])
    assert "pending" in json.dumps(status) and SUMMARY not in json.dumps(status)
    assert [d["id"] for d in call("list_deadlines", status="open")["items"]] == [alias]
    finished = call("get_deadline", id=key)
    assert finished["status"] == "completed" and finished["sync_status"] == "pending"
    return queued, alias


def import_staged(call, workspace, project):
    # Exercise the real recovery path after a completed local download. Use the
    # same staging key as sources.rs so neither call needs an external request.
    operation = str(uuid.uuid4())
    file_id = "file-smoke"
    key = hashlib.sha256(f"{project}\0cloud:{operation}\0{file_id}\0".encode()).hexdigest()
    staging = workspace / "source-imports" / key
    staging.mkdir(parents=True)
    body = b"Local attachment supplied for testing."
    digest = hashlib.sha256(body).hexdigest()
    (staging / digest).write_bytes(body)
    args = dict(project_id=project, operation_id=operation,
                file=dict(file_id=file_id, file_name="Imported.txt", mime_type="text/plain",
                          download_url="https://files.oaiusercontent.com/fixture?token=FAKE_ONLY"))
    saved = call("import_source", **args)
    assert saved["name"] == "Imported.txt" and saved["attachment_id"] == digest
    assert "FAKE_ONLY" not in json.dumps(saved)
    args["file"]["download_url"] += "_RENEWED"
    assert call("import_source", **args) == saved
    assert saved["id"] in {row["id"] for row in call("list_sources", project_id=project)["items"]}


def online(call, local, workspace, item, project, source, image, doc, queued, alias):
    def apply(action, **args):
        op = str(uuid.uuid4())
        receipt = call(action, operation_id=op, **args)
        assert receipt["operation_id"] == op
        return wait_applied(call, local, {op})[op]["result_id"]

    key = item["id"]
    rows = wait_applied(call, local, set(queued.values()))
    entity = rows[queued["create_entity"]]["result_id"]
    note = rows[queued["save_research_note"]]["result_id"]
    sheet = rows[queued["create_sheet"]]["result_id"]
    assert call("get_recovery_status")["sequence"] > 0
    assert project in {p["id"] for p in call("get_context")["projects"]}
    assert len(call("list_deadlines", status="all")["items"]) == 2
    synced = call("get_deadline", id=alias)
    assert synced["sync_status"] == "synced" and synced["id"] != alias
    saved = ui(local, "get_deadline", id=key)
    assert saved["description"] == "NEVER_SYNC" and saved["status"] == "completed"
    assert call("get_deadline", id=key, live=True)["description"] == saved["description"]
    assert len(call("list_deadlines", status="all", live=True)["items"]) == 2
    assert call("search_entities", query="Turnover", live=True)["items"][0]["id"] == entity
    receipt = call("get_operation_status", operation_id=queued["create_entity"], live=True)
    assert receipt["operations"][0]["result"]["id"] == entity
    entries = ui(local, "list_deadlines", status="all")
    assert len(entries) == 2
    assert next(d for d in entries if d["title"] == "Remote")["reminders"] == [{"before_minutes": 90}]
    suggestions = ui(local, "list_suggestions", document_id=key)
    assert len(suggestions) == 1 and suggestions[0]["text"] == "For local review"
    assert suggestions[0]["status"] == "pending"
    assert call("list_reminders", deadline_id=synced["id"])["items"]
    sessions = call("list_work_sessions", **{"from": "2099-04-27", "to": "2099-04-29"})
    assert sessions["items"][0]["deadline_id"] == synced["id"]

    assert call("search_entities", query="Turnover")["items"][0]["id"] == entity
    assert call("suggest_entities", text="Review Revenue")["items"][0]["id"] == entity
    assert call("list_entity_tags", kind="note", id=note)["items"][0]["id"] == entity
    context = call("get_entity_context", id=entity)
    assert {source, note} <= {row["id"] for row in context["items"]}
    result = call("search_research", deadline_id=key)["items"][0]
    assert result["id"] == note and result["summary"] == SUMMARY and result["quote"] == QUOTE
    evidence = result["evidence_id"]
    assert call("get_evidence", evidence_id=evidence)["quote"] == QUOTE
    assert call("list_source_notes", source_id=source)["items"][0]["evidence_id"] == evidence
    assert {source, image} <= {row["id"] for row in call("list_sources", project_id=project)["items"]}
    assert call("search_sources", query="annual sales", project_id=project)["items"][0]["page"] == 1
    assert call("read_source", id=source, page=1)["pages"][0]["text"] == QUOTE
    assert call("get_source_passage", id=source, page=1, paragraph=1)["quote"] == QUOTE
    assert call("read_source_image", id=image, page=1, image=1)["ready"]
    # Deliberately reject a non-ChatGPT URL. No external download or real signed URL.
    denied = call("import_source", fails=True, project_id=project, operation_id=str(uuid.uuid4()),
                  file={"file_id": "sample", "download_url": "file:///local.txt", "file_name": "sample.txt"})
    assert "local.txt" not in json.dumps(denied)
    import_staged(call, workspace, project)
    assert len(call("list_operations")["items"]) == len(rows)

    assert call("list_sheets", deadline_id=key)["items"][0]["id"] == sheet
    values = {"A1": "Item", "B1": "Total", "A2": "Sales", "B2": 125}
    created = ui(local, "read_sheet", id=sheet)
    assert created["title"] == "Budget" and created["cells"]["B2"]["raw"] == "=25*5"
    rev = created["revision"]
    ui(local, "cache_sheet_values", id=sheet, revision=rev, values=values)
    grid = call("read_sheet", id=sheet, range="A2:B2")
    assert grid["values_available"] and grid["cells"]["B2"]["value"] == 125
    assert any(row.get("sheet_id") == sheet for row in call("search_workspace", query="Budget")["items"])
    edit = rows[queued["propose_sheet_edit"]]["result_id"]
    assert call("read_sheet", id=sheet)["cells"]["B2"]["value"] == 125
    call("review_sheet_suggestion", fails=True, id=sheet, suggestion_id=edit, revision=rev, accept=True)
    current = call("read_document", deadline_id=key, outline_only=True)
    chart = apply("propose_document_edit", deadline_id=key, revision=current["revision"], mode="append",
                  text=f"Sales [[{evidence}]]\n[[sheet:{sheet}:{rev}:A1:B2:bar]]")
    call("review_suggestion", fails=True, id=chart, deadline_id=key, accept=True)
    assert call("read_document", deadline_id=key)["revision"] == current["revision"]
    # Approval remains a local user action. Only then is the linked chart visible.
    ui(local, "review_suggestion", id=chart, deadline_id=key, accept=True)
    blocks = call("read_document", deadline_id=key)["content"]["content"]
    figure = next(block["attrs"] for block in blocks if block["type"] == "figure")
    assert figure["sheet_id"] == sheet and figure["data"][1] == ["Sales", 125]
    assert call("get_research_trail", deadline_id=key)["citations"][0]["evidence_id"] == evidence

    issue = rows[queued["create_issue"]]["result_id"]
    assert call("list_issues", project_id=project)["items"][0]["id"] == issue
    detail = call("get_issue_context", id=issue)
    assert detail["segments"][0]["quote"] == "150" and detail["evidence"][0]["excerpt"] == QUOTE
    assert len(detail["replies"]) == 1
    assert doc["id"] in {row["id"] for row in call("get_connections", kind="source", id=source)["items"]}
    contents = call("read_project", project_id=project)["items"]
    assert {source, doc["id"], note, issue, sheet} <= {row["id"] for row in contents}
    apply("update_deadline", id=synced["id"], revision=synced["revision"], due_local="2099-05-03")
    moved = call("get_deadline", id=synced["id"])
    assert moved["due_local"] == "2099-05-03" and moved["status"] == "open"
    apply("update_deadline", id=synced["id"], revision=moved["revision"], status="completed")
    assert ui(local, "get_deadline", id=synced["id"])["status"] == "completed"
    assert not ui(local, "get_settings")["assistant"]


def exercise(directory, port, cert):
    desktop = desktop_tools(directory)
    legacy = connect(port, cert, desktop, legacy=True)
    call, invoked, names = connect(port, cert, desktop)
    local = free_port()
    data = directory / "workspace"
    env = dict(os.environ, TAURIS_DATA_DIR=str(data), TAURIS_CLOUD_WORKSPACE=str(data),
               TAURIS_CLOUD_URL=f"https://127.0.0.1:{port}", TAURIS_CLOUD_TOKEN=TOKEN,
               TAURIS_CLOUD_TOOLS="1", TAURIS_PORT=str(local), TAURIS_BACKUP_DIR="",
               TAURIS_DIST=str(ROOT / "dist"), SSL_CERT_FILE=str(cert))
    cmd = [str(BIN / "tauris-web")]
    with server(cmd, env, local):
        item = ui(local, "create_deadline", title="Local", description="NEVER_SYNC",
                  due_local="2099-04-01", timezone="Asia/Ho_Chi_Minh")
        project = ui(local, "get_context")["projects"][0]["id"]
        source = source_fixture(local, project, "Results.txt", QUOTE.encode())
        ui(local, "index_source", id=source, pages=[dict(page=1, text=QUOTE, locator="Page 1")], done=True)
        image = source_fixture(local, project, "Preview.png", PNG)
        block = dict(type="paragraph", attrs=dict(id="sales"), content=[dict(type="text", text="Sales are 150.")])
        doc = ui(local, "create_document", project_id=project, title="Report", content=dict(type="doc", content=[block]))
        ui(local, "set_preferences", cloud_sync=True)
        assert not ui(local, "get_settings")["assistant"]
        assert not (data / "bridge.json").exists()
        for _ in range(100):
            cloud = ui(local, "get_settings")["cloud_status"]
            assert not cloud["error"], cloud
            if cloud["last_sync"]:
                break
            time.sleep(.15)
        assert cloud["last_sync"], cloud
        assert call("get_deadline", id=item["id"])["sync_status"] == "synced"
        denied = legacy("tools/call", name="read_source", arguments={"id": source})
        assert "error" in denied or denied["result"].get("isError"), denied

    queued, alias = offline(call, item, source, doc)
    old = legacy("tools/call", name="list_operations", arguments={})["result"]
    assert json.loads(old["content"][0]["text"])["result"]["items"] == []
    with server(cmd, env, local):
        online(call, local, data, item, project, source, image, doc, queued, alias)
        assert not (data / "bridge.json").exists()
    assert len(call("list_deadlines", status="completed")["items"]) == 2
    assert call("search_entities", query="Turnover")["items"][0]["name"] == "Revenue"
    assert "NEVER_SYNC" not in json.dumps(call("get_deadline", id=item["id"]))
    call("read_source", fails=True, id=source)
    assert invoked == names | {"list_operations"}, names - invoked
    print("Cloud smoke passed. All 41 desktop tools exercised, including staged import and unsafe URL rejection, "
          "plus list_operations. Local MCP off, offline writes, live reads, review, consent and restart.")


def main(directory):
    os.chdir(ROOT / "cloud")
    key, cert = directory / "key.pem", directory / "cert.pem"
    subprocess.run(["openssl", "req", "-x509", "-newkey", "rsa:2048", "-nodes", "-keyout", key,
                    "-out", cert, "-days", "1", "-subj", "/CN=localhost",
                    "-addext", "subjectAltName=IP:127.0.0.1"], check=True, stderr=subprocess.DEVNULL)
    port = free_port()
    env = dict(os.environ, WRANGLER_SEND_METRICS="false", CI="true")
    flags = ["--config", "wrangler.example.jsonc", "--local", "--persist-to", str(directory / "state")]
    subprocess.run([WRANGLER, "d1", "migrations", "apply", "DB", *flags], check=True, env=env)
    with server([WRANGLER, "dev", *flags, "--port", str(port), "--ip", "127.0.0.1",
                 "--local-protocol", "https", "--https-key-path", key, "--https-cert-path", cert,
                 "--var", "OWNER_SECRET:" + OWNER, "--var", "SYNC_SECRET:" + TOKEN], env, port):
        exercise(directory, port, cert)


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as tmp:
        main(Path(tmp))
