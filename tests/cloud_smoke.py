"""Linux loopback smoke test. Uses local D1/KV and Durable Objects, disposable keys and a real tauris-web process."""
import base64
from concurrent.futures import ThreadPoolExecutor
from contextlib import ExitStack, contextmanager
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

from workspace_smoke import READS, WRITES, LIVE_WRITES, Workspace, check_personal_map, check_workspace
from mcp_smoke import (
    BIN, PNG, Client, boundary_rows, bulk_rows, check_boundary, check_bulk, check_deadline_defaults,
    check_entity_search,
    check_png, check_rollback, check_validation, duplicate_bulk, import_staged, invalid_bulk,
    source_fixture, ui,
)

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


@contextmanager
def restartable_desktop(cmd, env, local):
    """Stop the entire host between batches while Wrangler keeps its local D1."""
    with ExitStack() as running:
        @contextmanager
        def offline_batch():
            running.close()  # server exits and waits for tauris-web to terminate
            with socket.socket() as sock:
                assert sock.connect_ex(("127.0.0.1", local)) != 0
            yield
            running.enter_context(server(cmd, env, local))

        running.enter_context(server(cmd, env, local))
        yield offline_batch


@contextmanager
def adapter(workspace):
    # Ask the actual adapter binary, independently of any checked-in MCP schema.
    env = dict(os.environ, TAURIS_DATA_DIR=str(workspace))
    with subprocess.Popen([BIN / "tauris-mcp"], env=env, stdin=subprocess.PIPE,
                          stdout=subprocess.PIPE, text=True, encoding="utf-8") as proc:
        try:
            client = Client(proc)
            client.send("initialize", dict(protocolVersion="2025-11-25", capabilities={},
                                           clientInfo=dict(name="Inventory", version="1")))
            client.send("notifications/initialized", {}, notification=True)
            yield client
        finally:
            proc.stdin.close()
            try:
                proc.wait(timeout=3)
            except subprocess.TimeoutExpired:
                proc.kill()


def connect(port, cert, desktop, *, grant=2):
    origin = f"https://127.0.0.1:{port}"
    resource = origin + "/mcp"
    redirect = "https://chatgpt.com/connector_platform_oauth_redirect"
    context = ssl.create_default_context(cafile=cert)

    def request(path, payload=None, form=None, expect_error=None, empty_post=False, **headers):
        connection = http.client.HTTPSConnection("127.0.0.1", port, context=context, timeout=45)
        try:
            data = None
            if payload:
                data = json.dumps(payload)
                headers["Content-Type"] = "application/json"
            if form:
                data = urlencode(form)
                headers["Content-Type"] = "application/x-www-form-urlencoded"
            if empty_post:
                data = b""
                headers["Content-Length"] = "0"
            connection.request("POST" if data is not None else "GET", path, data, headers)
            response = connection.getresponse()
            raw = response.read().decode()
            if expect_error:
                assert response.status == expect_error, (path, response.status)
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
    assert action == "/authorize?tools=2"
    form = dict(secret=OWNER, handle=handle, decision="allow")
    if grant == 2:
        form["permission"] = re.search('name="permission" value="([^"]+)"', page)[1]
    target = "/authorize" if grant == 0 else f"/authorize?tools={grant}"
    _, approval = request(target, form=form, Origin=origin, Cookie=headers["Set-Cookie"].split(";")[0])
    # Capture the callback locally. No request goes to ChatGPT.
    code = parse_qs(urlsplit(approval["Location"]).query)["code"][0]
    reply, _ = request("/token", form=dict(grant_type="authorization_code", client_id=client,
                       code_verifier=verifier, redirect_uri=redirect, resource=resource, code=code))
    token = json.loads(reply)["access_token"]

    # OAuth and desktop sync are separate capabilities, even on one Worker.
    request("/mcp", dict(jsonrpc="2.0", id=1, method="tools/list", params={}),
            expect_error=401, Authorization="Bearer " + TOKEN, Accept="application/json, text/event-stream")
    for path in ["/live", "/sync"]:
        request(path, dict(workspace_id=str(uuid.uuid4())), expect_error=401, Authorization="Bearer " + token)

    def rpc(method, **params):
        raw, _ = request("/mcp", dict(jsonrpc="2.0", id=1, method=method, params=params),
                         Authorization="Bearer " + token, Accept="application/json, text/event-stream")
        return json.loads(raw)

    advertised = rpc("tools/list")["result"]["tools"]
    tools = {tool["name"]: tool for tool in advertised}
    if grant == 0:
        assert set(tools) == {"get_deadline", "list_deadlines", "list_operations", "create_deadline",
                              "update_deadline", "create_sheet", "propose_document_edit"}
        return rpc
    names = {tool["name"] for tool in desktop}
    assert len(desktop) == len(names) == 42
    expected = names | {"list_operations"}
    if grant == 1:
        desktop = json.loads((ROOT / "cloud/src/desktop-tools-v4.json").read_text())
        assert {t["name"] for t in desktop} == names
    if grant == 2:
        assert not (expected & (READS | WRITES | LIVE_WRITES))
        expected |= READS | WRITES | LIVE_WRITES
        assert len(expected) == 102
        stdio = {tool["name"]: tool for tool in desktop}
        desktop = json.loads((ROOT / "cloud/src/desktop-tools.json").read_text())
        assert {t["name"] for t in desktop} == expected - {"list_operations"}
        for tool in desktop:
            name = tool["name"]
            if name in stdio:
                assert stdio[name]["annotations"] == tool["annotations"], name
                schema = tool["inputSchema"]
                optional_fields = {
                    "get_connections": {"limit": "integer", "offset": "integer"},
                    "read_project": {"link_offset": "integer"},
                    "create_deadline": {"document_id": "string"},
                }.get(name)
                if optional_fields:
                    # Workspace extends the stdio inputs for pagination and
                    # promoting an existing standalone draft to a deadline.
                    fields = schema["properties"].copy()
                    for key, field_type in optional_fields.items():
                        assert field_type in fields.pop(key)["type"]
                    schema = {**schema, "properties": fields}
                assert stdio[name]["inputSchema"] == schema, name
    assert len(advertised) == len(tools) and tools.keys() == expected, expected ^ tools.keys()
    for tool in desktop:
        name = tool["name"]
        cloud = tools[name]
        assert cloud["annotations"] == tool["annotations"], name
        # Compare the complete published schemas, including nested object
        # constraints. Only the documented transport differences are allowed.
        local = tool["inputSchema"]
        remote = cloud["inputSchema"]
        assert remote.get("$defs") == local.get("$defs"), name
        assert remote["additionalProperties"] is False, name
        fields = remote["properties"].copy()
        if name in {"list_deadlines", "get_deadline", "search_entities", "get_operation_status"}:
            assert fields.pop("live")["type"] == "boolean", name
        if not tool["annotations"]["readOnlyHint"]:
            assert fields["operation_id"]["format"] == "uuid", name
            fields["operation_id"] = local["properties"]["operation_id"]
        assert fields == local.get("properties", {}), name
        optional = {"create_sheet": "cells", "propose_document_edit": "mode"}.get(name)
        assert set(remote.get("required", [])) == set(local.get("required", [])) - {optional}, name
    if grant == 1:
        return rpc
    writes = {name for name, tool in tools.items() if not tool["annotations"]["readOnlyHint"]}
    assert writes - names == WRITES | LIVE_WRITES, writes
    # Match setup's post-deploy check, including Node's empty POST body.
    request("/sync/catalog", empty_post=True, expect_error=401, Authorization="Bearer " + token)
    request("/sync/catalog", dict(method="tools/call"), expect_error=400, Authorization="Bearer " + TOKEN)
    probe, _ = request("/sync/catalog", empty_post=True, Authorization="Bearer " + TOKEN)
    assert json.loads(probe) == {"tools": [tool["name"] for tool in advertised]}, probe
    assert tools["import_source"]["_meta"]["openai/fileParams"] == ["file"]
    invoked = {}

    def call(tool, *, fails=False, **args):
        msg = rpc("tools/call", name=tool, arguments=args)
        reply = msg.get("result", {})
        if fails:
            assert "error" in msg or reply.get("isError"), (tool, msg)
            return msg
        assert "error" not in msg and not reply.get("isError"), (tool, msg)
        invoked.setdefault(tool, args)
        content = reply["content"]
        data = json.loads(next(item["text"] for item in content if item["type"] == "text"))["result"]
        if tool == "read_source_image":
            check_png(content, data)
        return data

    return call, invoked, advertised


QUOTE = "Annual sales total 125."
SUMMARY = "Sales are measured before expenses."
CELLS = {"A1": {"raw": "Item"}, "B1": {"raw": "Total"}, "A2": {"raw": "Sales"}, "B2": {"raw": "=25*5"}}


def wait_applied(call, local, expected):
    for _ in range(180):
        rows = call("list_operations", limit=50)["items"]
        found = {row["operation_id"]: row for row in rows if row["operation_id"] in expected}
        conflicts = [row for row in found.values() if row["status"] == "conflict"]
        assert not conflicts, conflicts
        if len(found) == len(expected) and all(row["status"] == "applied" for row in found.values()):
            return found
        time.sleep(.25)
    raise AssertionError((expected, found, ui(local, "get_settings")["cloud_status"]))


def offline(call, item, project, source, doc):
    # Only the Worker is running. Both queued creates and repeated requests
    # must be usable while the desktop, local adapter and tunnel are absent.
    key = item["id"]
    deadline = call("get_deadline", id=key)
    assert "NEVER_SYNC" not in json.dumps(deadline)
    call("read_document", fails=True, deadline_id=key)
    file_op = str(uuid.uuid4())
    call("save_file", operation_id=file_op, name="Offline.txt", data="YWJj", fails=True)
    assert not call("list_operations", operation_id=file_op)["items"]
    for status in ["trashed", "open"]:
        call("update_deadline", fails=True, operation_id=str(uuid.uuid4()), id=key,
             revision=deadline["revision"], status=status)
    call("set_preferences", fails=True, assistant=True)
    call("save_research_note", fails=True, operation_id=str(uuid.uuid4()), title="Private", body="Denied")
    queued = {}
    payloads = {}

    def enqueue(action, **args):
        op = str(uuid.uuid4())
        queued[action] = op
        payloads[action] = dict(operation_id=op, **args)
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
    invalid_bulk(call, project)
    rows = bulk_rows(project)
    batch_receipt = enqueue("bulk_create_entities", group_id=group, entities=rows)
    assert batch_receipt["count"] == len(rows) and "items" not in batch_receipt
    batch = queued["bulk_create_entities"]
    call("bulk_create_entities", fails=True, operation_id=batch, group_id=group, entities=rows[:1])
    pending_rows = check_entity_search(call, pending=batch)
    assert rows[0]["note"]["summary"] not in json.dumps(pending_rows)
    assert len(queued) == 13
    # Create a separate project offline. Resolve nested links, memberships,
    # and parent references after the actual UUIDs are assigned by Tauris.
    planned = enqueue("save_project", name="Offline project", color="#204060")["project_id"]
    planned_doc = enqueue("create_document", project_id=planned, title="Offline draft")["document_id"]
    bookmark = enqueue("create_source", project_id=planned, title="Saved site",
                       url="https://example.org/resource")["source_id"]
    enqueue("add_project_item", project_id=planned, kind="entity", id=entity)
    enqueue("save_position", project_id=planned, kind="entity", id=entity, x=42, y=-12, group="Figures")
    enqueue("bulk_add_project_items", project_id=planned, items=[
        dict(kind="note", id="pending:" + queued["save_research_note"]), dict(kind="sheet", id=sheet)
    ])
    enqueue("bulk_link_items", links=[
        dict(from_kind="document", from_id=planned_doc, to_kind="entity", to_id=entity, label="Describes"),
        dict(from_kind="entity", from_id=entity, to_kind="source", to_id=bookmark, label="Source")
    ])
    enqueue("update_document_info", id=planned_doc, title="Offline report", word_target=500,
            original_title="Offline draft", original_target=0)
    enqueue("set_focus", kind="project", id=planned)
    operations = call("list_operations", limit=50)["items"]
    assert len(operations) == len(queued) == 22, operations
    for private in [QUOTE, SUMMARY, rows[0]["note"]["summary"], "For local review", "=25*5", "Check sales", "The source gives 125.", "NEVER_SYNC"]:
        assert private not in json.dumps(operations)
    call("get_operation_status", fails=True, group_id=group, operation_id=queued["create_entity"])
    call("create_entity", fails=True, operation_id=queued["create_entity"], kind="topic", name="Different")
    grouped = json.dumps(call("get_operation_status", group_id=group))
    assert queued["create_entity"] in grouped and queued["save_research_note"] in grouped
    assert batch in grouped and rows[0]["note"]["summary"] not in grouped
    call("get_operation_status", fails=True, group_id=group, origin="local")
    status = call("get_operation_status", operation_id=queued["save_research_note"])
    assert "pending" in json.dumps(status) and SUMMARY not in json.dumps(status)
    assert [d["id"] for d in call("list_deadlines")["items"]] == [alias]
    finished = call("get_deadline", id=key)
    assert finished["status"] == "completed" and finished["sync_status"] == "pending"
    return queued, alias, payloads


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
    applied = rows[queued["save_project"]]["result_id"]
    draft = rows[queued["create_document"]]["result_id"]
    bookmark = rows[queued["create_source"]]["result_id"]
    assert call("get_context")["focus"]["id"] == applied
    assert call("get_document", document_id=draft)["word_target"] == 500
    snapshot = call("read_project", project_id=applied)
    assert snapshot["project"]["name"] == "Offline project"
    members = {m["id"]: m for m in snapshot["items"]}
    assert set(members) == {entity, draft, note, sheet, bookmark}, members
    assert members[draft]["title"] == "Offline report"
    assert members[bookmark]["title"] == "Saved site"
    assert [members[entity][k] for k in ("x", "y", "group")] == [42, -12, "Figures"]
    assert {(link["from_id"], link["to_id"], link["label"]) for link in snapshot["links"] if link["manual"]} == {
        (draft, entity, "Describes"), (entity, bookmark, "Source")
    }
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
    batch = call("get_operation_status", operation_id=queued["bulk_create_entities"], live=True)
    check_bulk(call, project, batch["operations"][0]["result"])
    check_entity_search(call, live=True)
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
    import_staged(call, workspace, project, cloud=True)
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


def check_conflict(call):
    # A structurally valid batch can only discover an existing identity
    # when replayed against the desktop. Verify both sides after rejection.
    op = str(uuid.uuid4())
    args = dict(operation_id=op, entities=duplicate_bulk())
    assert call("bulk_create_entities", **args)["status"] == "pending"
    for _ in range(180):
        row = call("list_operations", operation_id=op)["items"][0]
        if row["status"] != "pending":
            break
        time.sleep(.25)
    assert row["status"] == "conflict", row
    assert call("bulk_create_entities", **args)["status"] == "conflict"
    check_rollback(call)
    assert not call("search_entities", query="Rollback topic", live=True)["items"]


def check_local_receipt(call, op, local_id, remote_id=None):
    # A pre-Cloud client may already have chosen a plain UUID. Check both
    # lookup modes, then deliberately reuse this UUID in the Cloud namespace.
    for live in [True, False]:
        if remote_id is None:
            row = call("get_operation_status", operation_id=op, live=live)["operations"][0]
            assert row["operation_id"] == op and row["result"]["id"] == local_id, row
        row = call("get_operation_status", operation_id=op, origin="local", live=live)["operations"][0]
        assert row["operation_id"] == op and row["result"]["id"] == local_id, row
    remote = call("get_operation_status", operation_id=op, origin="cloud", live=True)["operations"]
    if remote_id is None:
        assert not remote, remote
    else:
        assert remote[0]["result"]["id"] == remote_id
        default = call("get_operation_status", operation_id=op, live=True)["operations"]
        assert default == remote


def check_disconnected(call, invoked, queueable, operation):
    # Use the same valid inputs that reached the live desktop. A transport
    # failure must be explicit and must never create a pending attachment,
    # file export or backup job for the next time Tauris opens.
    snapshot = {"get_deadline", "list_deadlines", "get_operation_status", "search_entities"}
    assert call("get_operation_status", operation_id=operation)["items"][0]["status"] == "applied"
    assert call("list_operations", operation_id=operation)["items"][0]["status"] == "applied"
    live = set(invoked) - queueable - snapshot - {"list_operations"}
    assert len(live) == 53, live

    def rejected(name):
        args = dict(invoked[name])
        if name in snapshot:
            args["live"] = True
        write = name in LIVE_WRITES or name == "import_source"
        if write:
            args["operation_id"] = str(uuid.uuid4())
        reply = call(name, fails=True, **args)
        assert "No live Tauris reply" in reply["result"]["content"][0]["text"], (name, reply)
        if write:
            assert not call("list_operations", operation_id=args["operation_id"])["items"]

    # The relay limits concurrent calls to eight.
    with ThreadPoolExecutor(max_workers=5) as pool:
        list(pool.map(rejected, sorted(live | snapshot)))
    print("All 53 live actions and 4 explicit live reads reported an offline desktop without queueing.")


def exercise(directory, port, cert):
    with adapter(directory / "inventory") as client:
        desktop = client.send("tools/list", {})["result"]["tools"]
    legacy = connect(port, cert, desktop, grant=0)
    prior_workspace = connect(port, cert, desktop, grant=1)
    call, invoked, advertised = connect(port, cert, desktop)
    local = free_port()
    data = directory / "workspace"
    env = dict(os.environ, TAURIS_DATA_DIR=str(data), TAURIS_CLOUD_WORKSPACE=str(data),
               TAURIS_CLOUD_URL=f"https://127.0.0.1:{port}", TAURIS_CLOUD_TOKEN=TOKEN,
               TAURIS_CLOUD_TOOLS="1", TAURIS_CLOUD_WORKSPACE_TOOLS="1", TAURIS_PORT=str(local), TAURIS_BACKUP_DIR="",
               TAURIS_DIST=str(ROOT / "dist"), SSL_CERT_FILE=str(cert))
    cmd = [str(BIN / "tauris-web")]
    # Simulate an upgrade from a local-only installation, then turn off
    # local MCP before starting the first Cloud-enabled host process.
    prior = {key: val for key, val in env.items() if not key.startswith("TAURIS_CLOUD_")}
    op = str(uuid.uuid4())
    with server(cmd, prior, local):
        ui(local, "set_preferences", assistant=True)
        with adapter(data) as client:
            saved = client.call("create_entity", operation_id=op, kind="topic", name="Before Cloud")
        ui(local, "set_preferences", assistant=False)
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
        # An existing full authorization for the previous 43 tools cannot
        # silently acquire management permissions from a Worker update.
        denied = prior_workspace("tools/call", name="add_project_item", arguments=dict(
            project_id="personal", kind="source", id=source, operation_id=str(uuid.uuid4())))
        assert "error" in denied or denied["result"].get("isError"), denied
        denied = legacy("tools/call", name="read_source", arguments={"id": source})
        assert "error" in denied or denied["result"].get("isError"), denied

    queued, alias, payloads = offline(call, item, project, source, doc)
    old = legacy("tools/call", name="list_operations", arguments={})["result"]
    assert json.loads(old["content"][0]["text"])["result"]["items"] == []
    restricted = prior_workspace("tools/call", name="list_operations", arguments={"limit": 50})["result"]
    old_rows = json.loads(restricted["content"][0]["text"])["result"]["items"]
    assert len(old_rows) == 13 and not any(row["action"] in WRITES for row in old_rows), old_rows
    restricted = prior_workspace("tools/call", name="get_operation_status",
                                 arguments={"operation_id": queued["save_project"]})["result"]
    assert not json.loads(restricted["content"][0]["text"])["result"]["items"]
    with restartable_desktop(cmd, env, local) as offline_batch:
        online(call, local, data, item, project, source, image, doc, queued, alias)
        for action, args in payloads.items():
            receipt = call(action, **args)
            assert receipt["status"] == "applied" and receipt["operation_id"] == queued[action], receipt
        assert not (data / "exports" / "Offline.txt").exists()
        restricted = prior_workspace("tools/call", name="get_operation_status",
                                     arguments={"operation_id": queued["save_project"], "live": True})["result"]
        assert not json.loads(restricted["content"][0]["text"])["result"]["operations"]
        check_local_receipt(call, op, saved["id"])
        call("create_entity", operation_id=op, kind="topic", name="After Cloud")
        remote = wait_applied(call, local, {op})[op]["result_id"]
        assert remote != saved["id"]
        check_local_receipt(call, op, saved["id"], remote)
        check_conflict(call)
        batch = str(uuid.uuid4())
        call("bulk_create_entities", operation_id=batch, entities=boundary_rows())
        wait_applied(call, local, {batch})
        saved = call("get_operation_status", operation_id=batch, live=True)["operations"][0]
        check_boundary(call, saved["result"])
        workspace = Workspace(call, lambda operations: wait_applied(call, local, operations), offline_batch)
        check_workspace(workspace, data, item, source, doc, lambda *a, **kw: ui(local, *a, **kw))
        check_personal_map(workspace)
        writes = {tool["name"] for tool in advertised if not tool["annotations"]["readOnlyHint"]}
        queueable = writes - LIVE_WRITES - {"import_source"}
        tested = set(queued) | workspace.offline_actions
        assert len(queueable) == 44 and tested == queueable, tested ^ queueable
        print(f"All {len(tested)} queued write tools passed with the desktop stopped, retry and restart.")
        check_validation(call, invoked, advertised, cloud=True)
        assert not (data / "bridge.json").exists()
    assert len(call("list_deadlines", status="completed")["items"]) == 2
    assert call("search_entities", query="Turnover")["items"][0]["name"] == "Revenue"
    assert "NEVER_SYNC" not in json.dumps(call("get_deadline", id=item["id"]))
    call("read_source", fails=True, id=source)
    check_entity_search(call)
    check_deadline_defaults(call)
    check_disconnected(call, invoked, queueable, queued["create_entity"])
    print(f"Cloud smoke passed. All {len(invoked)} tools with success and validation checks, "
          "including bulk import, rollback, local UUID collisions, staged import and unsafe URL rejection. "
          "Local MCP off during Cloud calls, offline writes, live reads, review, consent and restart.")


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
