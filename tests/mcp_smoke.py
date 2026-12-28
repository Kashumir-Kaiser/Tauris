"""Run an isolated JSON-RPC round trip using the built Tauris host and MCP binaries."""
import base64
import hashlib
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
import uuid

BIN = Path(os.environ.get("TAURIS_TEST_BIN", Path(__file__).resolve().parents[1] / "src-tauri" / "target" / "debug"))
SUFFIX = ".exe" if os.name == "nt" else ""


# One-pixel PNG exercises real binary content without a browser, path or file URL.
PNG = base64.b64decode("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=")


def ui(port, action, *, fails=False, **args):
    connection = http.client.HTTPConnection("127.0.0.1", port, timeout=5)
    try:
        connection.request("POST", "/api", json.dumps({"action": action, "args": args}), {
            "Content-Type": "application/json", "X-Tauris": "1",
            "Origin": f"http://127.0.0.1:{port}",
        })
        reply = json.load(connection.getresponse())
        if fails:
            assert "error" in reply, reply
            return
        assert "error" not in reply, reply
        return reply["result"]
    finally:
        connection.close()


class Client:
    def __init__(self, proc):
        self.out = proc.stdin
        self.replies = Queue()
        self.serial = 0
        self.invoked = {}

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

    def call(self, tool, fails=False, **args):
        result = self.send("tools/call", {"name": tool, "arguments": args})
        if fails:
            assert "error" in result or result["result"].get("isError"), (tool, result)
            return result
        assert "error" not in result and not result["result"].get("isError"), result
        self.invoked.setdefault(tool, args)
        data = result["result"]["structuredContent"]
        if tool == "read_source_image":
            check_png(result["result"]["content"], data)
        return data


def source_fixture(local, project, name, data):
    upload = ui(local, "begin_source_upload", name=name, size=len(data))["upload_id"]
    ui(local, "append_source_chunk", upload_id=upload, offset=0, data=base64.b64encode(data).decode())
    return ui(local, "finish_source_upload", upload_id=upload, project_id=project)["id"]


def import_staged(call, workspace, project, *, cloud):
    # Exercise the real recovery path after a completed local download. Use the
    # same staging key as sources.rs so neither call needs an external request.
    operation = str(uuid.uuid4())
    file_id = "file-smoke"
    key_id = ("cloud:" if cloud else "") + operation
    key = hashlib.sha256(f"{project}\0{key_id}\0{file_id}\0".encode()).hexdigest()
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


def check_png(content, data):
    image = next(item for item in content if item["type"] == "image")
    assert image["mimeType"] == "image/png" and base64.b64decode(image["data"]) == PNG
    assert data["ready"] and "data" not in data


def check_validation(call, invoked, tools, *, cloud):
    # Replay one successful invocation of *each* advertised tool with a
    # forbidden argument. A stale revision or unavailable PC is not a pass.
    names = {tool["name"] for tool in tools}
    assert invoked.keys() == names, names ^ invoked.keys()
    for tool in tools:
        name = tool["name"]
        args = invoked[name]
        invalid = [{**args, "unexpected_property": "fixture"}]
        for required in tool["inputSchema"].get("required", []):
            assert required in args, (name, required)
            invalid.append({k: v for k, v in args.items() if k != required})
            invalid.append({**args, required: None})
        if cloud and not tool["annotations"]["readOnlyHint"]:
            invalid.append({**args, "operation_id": "invalid-uuid"})
        for payload in invalid:
            rejected = call(name, fails=True, **payload)
            if cloud:
                assert "Invalid tool input" in rejected["result"]["content"][0]["text"], (name, rejected)
            else:
                assert rejected["error"]["code"] == -32602, (name, rejected)


def bulk_rows(project):
    return [
        dict(kind="ticker", name="Example Steel", symbol="hpg", exchange="hose",
             aliases=["Example Steel Corporation"], project_id=project,
             note=dict(title="Margin outlook", summary="Steel margins rose.", tags=["finance"],
                       url="https://example.org/margins", author="Analyst", published="2025-04-30",
                       locator="Page 4", quote="Higher margin.")),
        dict(kind="topic", name="Cash reserve", aliases=["Emergency Fund"], project_id=project),
        dict(kind="counterparty", name="Sample Buyer",
             note=dict(title="Buyer market", summary="Part of @{Steel industry}.")),
        dict(kind="macro_indicator", name="Mock GDP"),
        dict(kind="sector", name="Steel industry"),
    ]


def invalid_bulk(call, project):
    first = bulk_rows(project)[0]
    for rows in [
        [],
        [dict(kind="topic", name=f"Overflow {i}") for i in range(101)],
        [dict(kind="ticker", name="Missing symbol")],
        [dict(kind="topic", name="Wrong symbol", symbol="XYZ")],
        [dict(kind="topic", name="No note summary", note=dict(title="Missing"))],
        # A local note validation error occurs after inserting entities and
        # saving the first note. Its rollback must remove all of them.
        [duplicate_bulk()[0], dict(kind="topic", name="Bad source",
                                   note=dict(title="Invalid", summary="Broken URL", url="file:///denied"))],
        [{**first, "note": {**first["note"], "body": "unsupported"}}],
        [{**first, "unexpected": "unsupported"}],
    ]:
        call("bulk_create_entities", operation_id=str(uuid.uuid4()), entities=rows, fails=True)
    assert not call("search_entities", query="Overflow")["items"]
    assert not call("search_entities", query="Bad source")["items"]
    assert not call("search_entities", query="Rollback topic")["items"]


def duplicate_bulk():
    # The first row would save both an entity and a note. A collision on the
    # second (same exchange and symbol as Example Steel) must undo both.
    return [dict(kind="topic", name="Rollback topic",
                 note=dict(title="Rollback note", summary="No partial writes")),
            dict(kind="ticker", name="Duplicate", symbol="HPG", exchange="HOSE")]


def check_entity_search(call, *, pending=None, **options):
    matches = []
    for query in ["$HOSE:HPG", "  @{Cash   RESERVE}  ", "@{emergency   FUND}"]:
        page = call("search_entities", query=query, **options)
        assert len(page["items"]) == 1, (query, page)
        row = page["items"][0]
        assert row["name"] == ("Example Steel" if query.startswith("$") else "Cash reserve"), row
        if pending:
            assert row["sync_status"] == "pending" and row["operation_id"] == pending, row
            assert row.get("id") is None and row["batch_index"] == (0 if query.startswith("$") else 1), row
        matches.append(row)
    return matches


def check_bulk(call, project, result):
    rows = bulk_rows(project)
    items = result["items"]
    assert result["count"] == len(items) == len(rows)
    assert [item["name"] for item in items] == [row["name"] for row in rows]
    assert len({item["id"] for item in items}) == len(rows)
    for row, item in zip(rows, items):
        assert bool(item.get("note_id")) == ("note" in row), item
    stock, topic, alias = check_entity_search(call)
    assert topic["id"] == alias["id"] == items[1]["id"]
    assert stock["id"] == items[0]["id"]
    note_id = items[0]["note_id"]
    notes = call("search_research", project_id=project, query="Margin outlook")["items"]
    assert len(notes) == 1 and notes[0]["id"] == note_id, notes
    for field, value in rows[0]["note"].items():
        assert notes[0][field] == value, (field, notes)
    assert call("list_entity_tags", kind="note", id=note_id)["items"][0]["id"] == stock["id"]
    context = call("get_entity_context", id=stock["id"], project_id=project)
    assert note_id in {item["id"] for item in context["items"]}
    # Minimal note on a row without project_id lands in Personal. A mention
    # of a later row must resolve to that entity without creating a duplicate.
    buyer = call("search_research", project_id="personal", query="Buyer market")["items"]
    assert len(buyer) == 1 and buyer[0]["id"] == items[2]["note_id"], buyer
    targets = call("list_entity_tags", kind="note", id=buyer[0]["id"])["items"]
    assert {target["id"] for target in targets} == {items[2]["id"], items[4]["id"]}, targets


def check_rollback(call):
    assert not call("search_entities", query="Rollback topic")["items"]
    assert not call("search_research", query="Rollback note")["items"]


def bulk_import(call, project):
    invalid_bulk(call, project)
    check_rollback(call)
    group, op = str(uuid.uuid4()), str(uuid.uuid4())
    args = dict(operation_id=op, group_id=group, entities=bulk_rows(project))
    result = call("bulk_create_entities", **args)
    assert call("bulk_create_entities", **args) == result
    receipts = call("get_operation_status", operation_id=op)["operations"]
    assert len(receipts) == 1 and receipts[0]["result"] == result
    grouped = call("get_operation_status", group_id=group)["operations"]
    assert [row["operation_id"] for row in grouped] == [op]
    assert "Steel margins rose" not in json.dumps(grouped)
    call("bulk_create_entities", fails=True, **{**args, "entities": args["entities"][:1]})
    check_bulk(call, project, result)
    call("bulk_create_entities", fails=True, operation_id=str(uuid.uuid4()), entities=duplicate_bulk())
    check_rollback(call)

    saved = call("bulk_create_entities", operation_id=str(uuid.uuid4()), entities=boundary_rows())
    check_boundary(call, saved)


def boundary_rows():
    return [dict(kind="topic", name=f"Boundary {i:03d}") for i in range(100)]


def check_boundary(call, saved):
    # Exact upper bound, including the last record and pagination lookahead.
    assert saved["count"] == len(saved["items"]) == 100
    first = call("search_entities", query="Boundary", limit=99)
    assert len(first["items"]) == first["next_offset"] == 99
    assert [r["id"] for r in first["items"]] == [r["id"] for r in saved["items"][:99]]
    last = call("search_entities", query="Boundary", offset=first["next_offset"])
    assert last["next_offset"] is None and last["items"][0]["id"] == saved["items"][99]["id"]


def check_deadline_defaults(call):
    # Both transports should default to open items and a page size of 20.
    assert all(row["status"] == "open" for row in call("list_deadlines")["items"])
    for day in range(1, 22):
        call("create_deadline", title=f"Page {day}", operation_id=str(uuid.uuid4()),
             due_local=f"2099-12-{day:02d}", timezone="Asia/Ho_Chi_Minh")
    page = call("list_deadlines", query="Page")
    assert len(page["items"]) == page["next_offset"] == 20, page
    last = call("list_deadlines", query="Page", offset=page["next_offset"])
    assert last["next_offset"] is None and [d["title"] for d in last["items"]] == ["Page 21"], last


def sheets(call, port, deadline):
    args = dict(operation_id="sheet", title="Revenue", deadline_id=deadline,
                cells={"A1": {"raw": "Price", "bold": True},
                       "B1": {"raw": "Total", "bold": True},
                       "A2": {"raw": "30", "format": "currency"},
                       "B2": {"raw": "=A2*2", "format": "currency"}})
    saved = call("create_sheet", **args)
    assert call("create_sheet", **args) == saved
    assert call("create_sheet", **{**args, "operation_id": "recovered-sheet"})["id"] == saved["id"]
    call("create_sheet", fails=True, **{**args, "title": "Different"})
    call("create_sheet", fails=True, **{**args, "operation_id": "different", "cells": {}})
    assert len(call("list_sheets", deadline_id=deadline)["items"]) == 1
    sid, revision = saved["id"], saved["revision"]
    assert any(row.get("sheet_id") == sid for row in call("search_workspace", query="Revenue")["items"])
    initial = call("read_sheet", id=sid, range="B2")
    assert list(initial["cells"]) == ["B2"] and not initial["values_available"]
    assert initial["cells"]["B2"]["raw"] == "=A2*2"
    assert "value" not in initial["cells"]["B2"]
    call("read_sheet", id=sid, range="A1:ZZ99999", fails=True)
    values = {"A1": "Price", "B1": "Total", "A2": 30, "B2": 60}
    call("cache_sheet_values", fails=True, id=sid, revision=revision, values=values)
    ui(port, "cache_sheet_values", operation_id="cache", id=sid, revision=revision, values=values)
    cached = call("read_sheet", id=sid, range="A2:B2")
    assert cached["values_available"] and cached["cells"]["B2"]["value"] == 60

    edit = dict(id=sid, operation_id="edit-sheet", revision=revision,
                changes={"A2": "35"}, reason="Update the price")
    pending = call("propose_sheet_edit", **edit)
    assert call("propose_sheet_edit", **edit) == pending
    assert call("propose_sheet_edit", **{**edit, "operation_id": "recovered-edit"})["id"] == pending["id"]
    call("propose_sheet_edit", fails=True, **{**edit, "changes": {"A2": "999"}})
    call("propose_sheet_edit", fails=True, **{**edit, "operation_id": "too-many",
                                               "changes": {f"A{i+1}": "1" for i in range(501)}})
    assert call("read_sheet", id=sid)["cells"]["A2"]["value"] == 30
    review = dict(id=sid, suggestion_id=pending["id"], revision=revision, accept=True)
    call("review_sheet_suggestion", fails=True, **review)

    # A document proposal and a second sheet proposal reference the pre-edit revision.
    doc = call("read_document", deadline_id=deadline, outline_only=True)

    def figure(op, rev):
        return call("propose_document_edit", operation_id=op, deadline_id=deadline,
                    revision=doc["revision"], mode="append",
                    text=f"[[sheet:{sid}:{rev}:A1:B2:table]]")

    old_figure = figure("old-figure", revision)
    competing = call("propose_sheet_edit", **{**edit, "operation_id": "competing",
                                                "changes": {"A2": "45"}})
    ui(port, "review_sheet_suggestion", operation_id="accept-sheet", **review)
    latest = call("read_sheet", id=sid)
    assert latest["revision"] > revision and latest["cells"]["A2"]["raw"] == "35"
    assert not latest["values_available"] and "value" not in latest["cells"]["B2"]
    ui(port, "cache_sheet_values", fails=True, operation_id="stale-cache",
       id=sid, revision=revision, values=values)
    call("propose_sheet_edit", fails=True, **{**edit, "operation_id": "stale-sheet"})
    ui(port, "review_sheet_suggestion", fails=True, operation_id="stale-review",
       id=sid, suggestion_id=competing["id"], revision=latest["revision"], accept=True)
    ui(port, "review_suggestion", fails=True, operation_id="stale-figure",
       id=old_figure["id"], deadline_id=deadline, accept=True)
    ui(port, "cache_sheet_values", operation_id="refresh", id=sid, revision=latest["revision"],
       values={**values, "A2": 35, "B2": 70})
    current = figure("new-figure", latest["revision"])
    ui(port, "review_suggestion", operation_id="accept-figure", deadline_id=deadline,
       id=current["id"], accept=True)
    blocks = call("read_document", deadline_id=deadline)["content"]["content"]
    figure_attrs = next(block["attrs"] for block in blocks if block["type"] == "figure")
    assert figure_attrs["sheet_id"] == sid and figure_attrs["revision"] == latest["revision"]
    assert figure_attrs["data"] == [["Price", "Total"], [35, 70]]
    assert figure_attrs["formulas"][1] == ["35", "=A2*2"]
    assert figure_attrs["formats"][1] == ["currency", "currency"]


def projects(client, port, workspace):
    call = client.call
    project = ui(port, "save_project", name="Finance", color="#30846f")["id"]
    doc = ui(port, "create_document", title="Valuation", project_id=project)["id"]
    data = b"Annual sales total 125."
    source = source_fixture(port, project, "Lecture.txt", data)
    ui(port, "index_source", id=source, pages=[dict(page=1, text=data.decode(), locator="Page 1")], done=True)
    assert call("list_sources", project_id=project)["items"][0]["id"] == source
    assert call("search_sources", query="annual sales", project_id=project)["items"][0]["page"] == 1
    assert call("read_source", id=source, page=1)["pages"][0]["text"] == data.decode()
    call("import_source", fails=True, project_id=project, operation_id="bad-import",
         file={"file_id": "bad", "download_url": "file:///local.txt"})
    note = call("save_research_note", operation_id="finance-note", project_id=project,
                source_id=source, source_page=1, title="Lecture note", quote=data.decode())
    assert call("search_research", project_id=project)["items"][0]["id"] == note["id"]
    current = call("read_document", document_id=doc)
    paragraph = {"type": "paragraph", "attrs": {"id": "sales"},
                 "content": [{"type": "text", "text": "Sales are 150."}]}
    saved = ui(port, "save_document", document_id=doc, revision=current["revision"],
               content={"type": "doc", "content": [paragraph]})
    issue = call("create_issue", operation_id="sales-issue", kind="document", file_id=doc,
                 file_revision=saved["revision"], body="Check sales", links=[{"kind":"source","id":source,"locator":"Page 1"}],
                 segments=[{"block_id":"sales","start":10,"end":13,"quote":"150"}])
    iid = issue["id"]
    ui(port, "set_focus", kind="issue", id=iid)
    assert call("get_context")["focus"]["id"] == iid
    assert call("list_issues",project_id=project)["items"][0]["id"] == iid
    page = call("read_project", project_id=project)
    assert {item["id"] for item in page["items"]} == {source,doc,note["id"],iid}
    link = dict(operation_id="link-source",from_kind="document",from_id=doc,
                to_kind="source",to_id=source,label="Checks",locator="Page 1")
    assert call("link_items", **link) == call("link_items", **link)
    assert doc in {item["id"] for item in call("get_connections",kind="source",id=source)["items"]}
    context = call("get_issue_context",id=iid)
    assert context["segments"][0]["quote"] == "150" and not context["stale"]
    assert context["evidence"][0]["excerpt"] == data.decode()
    assert context["workspace_url"].endswith(iid)
    reply = dict(operation_id="answer-sales",id=iid,revision=issue["revision"],body="The lecture gives 125.")
    assert call("reply_to_issue", **reply) == call("reply_to_issue", **reply)
    assert len(call("get_issue_context",id=iid)["replies"]) == 1
    call("update_issue", fails=True, id=iid, status="resolved", revision=2)
    patch = call("propose_document_edit", operation_id="fix-sales", document_id=doc, issue_id=iid,
                 revision=saved["revision"],mode="replace_selection",block_id="sales",
                 original="150",text="125", **{"from":10,"to":13})
    assert call("read_document",document_id=doc)["revision"] == saved["revision"]
    ui(port,"review_suggestion",document_id=doc,id=patch["id"],accept=True)
    edited = call("read_document",document_id=doc)["content"]["content"][0]["content"]
    assert "".join(n["text"] for n in edited) == "Sales are 125."
    assert call("get_issue_context",id=iid)["status"] != "resolved"
    image = source_fixture(port, project, "Preview.png", PNG)
    assert call("read_source_image", id=image, page=1, image=1)["ready"]
    import_staged(call, workspace, project, cloud=False)
    bulk_import(call, project)


def anchored_transcript(call, port):
    project = ui(port, "save_project", name="Interview", color="#708090")["id"]
    # Fixture indexes one spoken cue using the same payload as the local worker.
    line = "💡 Revenue\nRevenue"
    raw = ("WEBVTT\n\n00:01.500 --> 00:02.750\n<v Kai>" + line).encode()
    upload = ui(port, "begin_source_upload", name="Interview.vtt", size=len(raw))["upload_id"]
    ui(port, "append_source_chunk", upload_id=upload, offset=0, data=base64.b64encode(raw).decode())
    saved = ui(port, "finish_source_upload", upload_id=upload, project_id=project)
    assert saved["format"] == "vtt"
    source = saved["id"]
    cue = dict(page=1, text=line, start_ms=1500, end_ms=2750, speaker="Kai",
               locator="00:00:01.500 – 00:00:02.750")
    ui(port, "index_source", id=source, pages=[cue], done=True)
    passage = call("get_source_passage", id=source, start_ms=1700, paragraph=2)
    anchor = passage["source_anchor"]
    assert passage["text"] == "Revenue" and "💡" not in str(passage)
    assert passage["quote"] == "Revenue" and anchor == dict(page=1, start=11, end=18,
        paragraph=2, start_ms=1500, end_ms=2750, speaker="Kai", status="exact"), passage
    assert "?page=1" in passage["workspace_url"] and "start=11" in passage["workspace_url"]
    assert call("search_sources", id=source, query="revenue")["items"][0]["speaker"] == "Kai"
    call("get_source_passage", id=source, start_ms=2750, fails=True)
    call("get_source_passage", id=source, start=1, end=2, fails=True)
    args = dict(title="Revenue", project_id=project, source_id=source, source_page=1, quote="Revenue")
    call("save_research_note", operation_id="ambiguous", fails=True, **args)
    call("save_research_note", operation_id="wrong", source_anchor={**anchor, "start":10},
         fails=True, **args)
    group = "interview-review"
    entity_args = dict(operation_id="ticker", group_id=group, kind="ticker", symbol="DEMO",
                       name="Example Holdings", project_id=project)
    entity = call("create_entity", **entity_args)
    assert call("create_entity", **entity_args) == entity
    assert call("search_entities", query="DEMO")["items"][0]["id"] == entity["id"]
    assert call("suggest_entities", text="Check Example Holdings")["items"][0]["id"] == entity["id"]
    note = call("save_research_note", group_id=group, operation_id="interview-note",
                source_anchor=anchor, entity_ids=[entity["id"]], **args)
    assert "_source_context" not in note and note["source_anchor"] == anchor
    assert call("list_source_notes", source_id=source)["items"][0]["evidence_id"] == note["evidence_id"]
    assert call("list_entity_tags", kind="note", id=note["id"])["items"][0]["id"] == entity["id"]
    call("tag_entity", group_id=group, operation_id="link-interview",
         kind="source", id=source, entity_id=entity["id"])
    context = call("get_entity_context", id=entity["id"], project_id=project)
    assert {source, note["id"]}.issubset({item["id"] for item in context["items"]}), context
    operations = call("get_operation_status", group_id=group)["operations"]
    assert [op["operation_id"] for op in operations] == ["ticker", "interview-note", "link-interview"], operations
    receipt = call("get_operation_status", operation_id="interview-note")["operations"][0]
    assert receipt["result"]["id"] == note["id"]
    call("get_operation_status", group_id=group, operation_id="ticker", fails=True)
    assert call("get_recovery_status")["sequence"] >= receipt["sequence"]
    block = {"type": "paragraph", "attrs": {"id": "question"},
             "content": [{"type": "text", "text": "Check revenue."}]}
    copy = ui(port, "create_document", title="Recovered copy", project_id=project,
              content={"type": "doc", "content": [block]})
    assert call("read_document", document_id=copy["id"])["content"]["content"][0] == block
    locator = "page=1&start=11&end=18&paragraph=2&start_ms=1500&end_ms=2750"
    issue = call("create_issue", operation_id="cue-issue", kind="document", file_id=copy["id"],
                 file_revision=copy["revision"], body="Check the speaker.",
                 links=[{"kind": "source", "id": source, "locator": locator}],
                 segments=[{"block_id": "question", "start": 6, "end": 13, "quote": "revenue"}])
    preview = call("get_issue_context", id=issue["id"])["evidence"][0]
    assert preview["excerpt"] == "Revenue" and preview["source_anchor"] == anchor, preview
    assert call(preview["tool"], **preview["args"])["text"] == "Revenue"
    for text, status in [("Prefix " + line, "moved"), (line + " " + line, "ambiguous"),
                         ("Revised excerpt", "missing"), (line, "exact")]:
        ui(port, "index_source", id=source, pages=[{**cue, "text":text}], done=True)
        evidence = call("get_evidence", evidence_id=note["evidence_id"])
        assert "_source_context" not in evidence
        assert evidence["source_anchor"]["status"] == status and evidence["quote"] == "Revenue", evidence


def exercise(proc, port, workspace):
    client = Client(proc)
    hello = client.send("initialize", {
        "protocolVersion": "2025-11-25", "capabilities": {},
        "clientInfo": {"name": "Tauris smoke", "version": "1.0"},
    })
    assert hello["result"]["serverInfo"]["name"] == "tauris", hello
    client.send("notifications/initialized", {}, notification=True)
    tools = client.send("tools/list", {})["result"]["tools"]
    advertised = {tool["name"] for tool in tools}
    assert len(tools) == len(advertised) == 42
    writes = {tool["name"] for tool in tools if not tool["annotations"]["readOnlyHint"]}
    assert writes == {"bulk_create_entities", "create_entity", "tag_entity", "create_deadline", "update_deadline", "save_research_note",
                      "propose_document_edit", "schedule_work_session", "create_sheet",
                      "propose_sheet_edit", "create_issue", "reply_to_issue", "import_source", "link_items"}, tools
    for tool in tools:
        if tool["name"] in writes:
            schema = tool["inputSchema"]
            assert "operation_id" in schema["required"] and "group_id" in schema["properties"], tool
    assert not advertised.intersection({"restore_point", "restore_item", "restore_backup", "undo",
                                        "untag_entity", "update_entity", "index_source"})
    file_tool = next(t for t in tools if t["name"] == "import_source")
    assert file_tool["_meta"]["openai/fileParams"] == ["file"]
    schema = file_tool["inputSchema"]
    file = schema["properties"]["file"]
    assert file["type"] == "object", file
    assert set(file["required"]) == {"file_id", "download_url"}, file
    assert set(file["properties"]) == {"file_id", "download_url", "mime_type", "file_name"}
    assert all(value["type"] == "string" for value in file["properties"].values()), file
    assert not advertised.intersection({"save_document", "read_file", "set_preferences",
                                        "save_sheet", "delete_sheet", "review_sheet_suggestion"})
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
    sheets(call, port, key)
    projects(client, port, workspace)
    anchored_transcript(call, port)
    complete = call("update_deadline", operation_id="complete", id=second["id"],
                    revision=second["revision"], status="completed")
    call("update_deadline", fails=True, operation_id="reopen", id=second["id"],
         revision=complete["revision"], status="open")
    assert ui(port, "get_deadline", id=second["id"])["status"] == "completed"
    check_deadline_defaults(call)
    check_validation(call, client.invoked, tools, cloud=False)
    ui(port, "set_preferences", operation_id="disable", assistant=False)
    call("get_context", fails=True)
    print(f"MCP smoke passed ({len(tools)} tools with success and validation checks, "
          "bulk import and rollback, image and staged attachment, receipts, replay, disconnect).")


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
                        exercise(proc, port, Path(directory))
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
