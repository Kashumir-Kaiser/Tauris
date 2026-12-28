"""Check Cloud workspace requests against the actual desktop receipts and app state."""

import base64
import hashlib
import json
import time
import uuid


# This inventory is independent from the generated catalogs. A missing
# feature must fail before a reduced tool list can make tests look green.
WRITES = set("""
    add_project_item bulk_add_project_items bulk_link_items save_position set_focus
    save_project remove_project_item unlink_items update_document_info create_document
    create_source update_entity untag_entity reindex_entities trash_entity restore_entity
    update_issue delete_issue delete_work_session delete_sheet update_research_note
    save_document save_sheet review_suggestion review_sheet_suggestion set_preferences
    purge_entity undo_deadline restore_item restore_point restore_backup
""".split())
LIVE_WRITES = {"export_source", "load_file", "save_file", "create_backup", "protect_now"}
READS = set("""
    get_bootstrap get_today get_activity get_changes get_settings list_items
    list_trashed_entities entity_deletion_info unavailable_entity_ids list_entity_tags_batch
    get_sheet list_sheet_suggestions get_document list_notes list_revisions list_suggestions
    list_backups read_source_chunk read_file list_recovery_points recovery_storage preview_point
    verify_backup
""".split())
REVIEW = set("""
    save_document save_sheet review_suggestion review_sheet_suggestion purge_entity
    undo_deadline restore_item restore_point restore_backup
""".split())


def operation():
    return str(uuid.uuid4())


class Workspace:
    def __init__(self, call, wait, offline_batch):
        self.call = call
        self.wait = wait
        self.offline_batch = offline_batch
        self.offline_actions = set()
        self.pending_reviews = {}

    def many(self, writes):
        # Submit and retry while no host process exists. A successful write
        # also needs a desktop receipt with the same UUID after reconnection.
        submissions = []
        with self.offline_batch():
            for action, args in writes:
                op = operation()
                payload = dict(operation_id=op, **args)
                receipt = self.call(action, **payload)
                assert receipt["operation_id"] == op and receipt["status"] == "pending", receipt
                if action in REVIEW:
                    assert receipt["requires_local_review"], receipt
                assert self.call(action, **payload) == receipt
                submissions.append((action, payload))
            pending = self.call("list_operations", status="pending", limit=50)["items"]
            expected = {args["operation_id"]: action for action, args in submissions}
            assert {row["operation_id"]: row["action"] for row in pending} == expected, pending
        self.wait(set(expected))
        saved = []
        for action, args in submissions:
            op = args["operation_id"]
            replay = self.call(action, **args)
            assert replay["status"] == "applied" and replay["operation_id"] == op, replay
            ops = self.call("get_operation_status", operation_id=op, live=True)["operations"]
            assert len(ops) == 1 and ops[0]["operation_id"] == "cloud:" + op, ops
            if action in REVIEW - {"save_document", "save_sheet"}:
                result = ops[0]["result"]
                assert result["status"] == "awaiting_local_review" and result["action"] == action, ops
                assert "operation_id" not in result["request"]
                for field, value in args.items():
                    if field != "operation_id":
                        assert result["request"][field] == value, (field, result)
                self.pending_reviews["cloud:" + op] = result
            saved.append(ops[0]["result"])
            self.offline_actions.add(action)
        return saved

    def write(self, action, **args):
        return self.many([(action, args)])[0]

    def conflict(self, action, **args):
        # Invalid object references and stale versions can only be resolved
        # when the operation reaches the desktop.
        op = operation()
        result = self.call(action, operation_id=op, **args)
        assert result["status"] == "pending"
        for _ in range(120):
            row = self.call("list_operations", operation_id=op)["items"][0]
            if row["status"] != "pending":
                break
            time.sleep(.25)
        assert row["status"] == "conflict", row
        assert self.call(action, operation_id=op, **args)["status"] == "conflict"


def batches(items):
    return [items[start:start + 100] for start in range(0, len(items), 100)]


def check_personal_map(workspace):
    call = workspace.call
    write = workspace.write
    project = "personal"
    # A large Personal workspace has both a wide hub and nested subcategories.
    # It exceeds a single tool page, the connections cap and the link cap.
    names = [f"Map fixture {index:03d}" for index in range(677)]
    result = workspace.many([
        ("bulk_create_entities", dict(entities=[dict(kind="topic", name=n) for n in chunk]))
        for chunk in batches(names)
    ])
    created = [item for batch in result for item in batch["items"]]
    assert [item["name"] for item in created] == names
    ids = [item["id"] for item in created]
    assert len(set(ids)) == len(names)
    nodes = [dict(kind="entity", id=key, x=index % 25 * 250, y=index // 25 * 120,
                  pinned=True, group=f"Division {index % 6}", label=name)
             for index, (key, name) in enumerate(zip(ids, names))]
    first = write("add_project_item", project_id=project, kind="entity", id=ids[0])
    assert first["id"] == ids[0] and first["project_id"] == project
    assert project in {p["id"] for p in call("get_connections", kind="entity", id=ids[0])["projects"]}
    write("save_position", project_id=project, **nodes[0])
    # A failing second entry must roll the first back.
    workspace.conflict("bulk_add_project_items", project_id=project,
                       items=[nodes[1], dict(kind="entity", id=operation())])
    assert not call("list_items", project_id=project, query=names[1])["items"]
    edges = [dict(from_kind="entity", from_id=ids[0 if index <= 350 else index % 6 + 1],
                  to_kind="entity", to_id=ids[index], label="Includes", locator="")
             for index in range(1, len(ids))]
    writes = [("bulk_add_project_items", dict(project_id=project, items=chunk))
              for chunk in batches(nodes[1:])]
    rows = workspace.many(writes)
    assert [i["id"] for row in rows for i in row["items"]] == ids[1:]
    assert sum(row["count"] for row in rows) == len(ids) - 1
    workspace.conflict("bulk_link_items", links=[edges[0], {**edges[1], "to_id": operation()}])
    assert not call("get_connections", kind="entity", id=ids[0])["links"]
    rows = workspace.many([("bulk_link_items", dict(links=chunk)) for chunk in batches(edges)])
    assert sum(row["count"] for row in rows) == len(edges)
    assert [i["to_id"] for row in rows for i in row["links"]] == ids[1:]
    for tool, payload in [
        ("bulk_add_project_items", dict(project_id=project, items=[])),
        ("bulk_add_project_items", dict(project_id=project, items=nodes[:101])),
        ("bulk_add_project_items", dict(project_id=project, items=[{**nodes[0], "bogus": True}])),
        ("bulk_link_items", dict(links=[])), ("bulk_link_items", dict(links=edges[:101])),
        ("bulk_link_items", dict(links=[{**edges[0], "bogus": True}])),
    ]:
        call(tool, operation_id=operation(), fails=True, **payload)

    def edge_key(edge):
        return tuple(edge[name] for name in ("from_kind", "from_id", "to_kind", "to_id", "label", "locator"))

    expected = {edge_key(edge) for edge in edges}
    observed_nodes, observed_edges = {}, set()
    offset, link_pages = 0, 0
    while True:
        args = dict(project_id=project, query="Map fixture", kind="entity", limit=100, offset=offset)
        page = call("read_project", **args)
        assert page["total"] == len(ids), page["total"]
        assert len(page["items"]) == min(100, len(ids) - offset)
        for item in page["items"]:
            assert item["id"] not in observed_nodes
            observed_nodes[item["id"]] = item
        item_page = page
        while True:
            for edge in page["links"]:
                assert edge["manual"]
                observed_edges.add(edge_key(edge))
            cursor = page.get("next_link_offset")
            if cursor is None:
                assert not page["more_links"]
                break
            assert cursor > args.get("link_offset", 0) and page["more_links"]
            args["link_offset"] = cursor
            page = call("read_project", **args)
            assert page["items"] == item_page["items"]
            link_pages += 1
        if item_page["next_offset"] is None:
            break
        assert item_page["next_offset"] > offset
        offset = item_page["next_offset"]
    assert link_pages and len(observed_nodes) == 677
    assert observed_edges == expected, (len(observed_edges), len(expected))
    for node, title in zip(nodes, names):
        row = observed_nodes[node["id"]]
        assert row["title"] == title and all(row[k] == v for k, v in node.items()), (row, node)
    offset = 0
    hub = []
    while True:
        page = call("get_connections", kind="entity", id=ids[0], limit=100, offset=offset)
        hub.extend(edge_key(edge) for edge in page["links"])
        if page.get("next_offset") is None:
            break
        assert page["next_offset"] > offset
        offset = page["next_offset"]
    assert len(hub) == 350 and set(hub) == {edge_key(edge) for edge in edges[:350]}
    # Verify detach, reattach and unlink independently. Neither detaching
    # an item nor removing a link should destroy an entity.
    final = edges[-1]
    write("unlink_items", **{k: v for k, v in final.items() if k != "label"})
    assert not call("get_connections", kind="entity", id=ids[-1])["links"]
    write("remove_project_item", project_id=project, kind="entity", id=ids[-1])
    assert not call("list_items", project_id=project, query=names[-1])["items"]
    assert call("list_items", query=names[-1])["items"][0]["id"] == ids[-1]
    write("add_project_item", project_id=project, **nodes[-1])
    write("link_items", **final)
    restored = call("read_project", project_id=project, query=names[-1])
    assert restored["items"][0]["id"] == ids[-1]
    assert {edge_key(edge) for edge in restored["links"]} == {edge_key(final)}
    print("Personal map verified. All 677 nodes with layout and 676 links, including paged hub, batch rollback and reattachment.")


def check_files(workspace, data, source):
    call = workspace.call
    # File bytes may travel over a live call, never via the offline queue.
    raw = b"Private, synthetic attachment."
    encoded = base64.b64encode(raw).decode()
    op = operation()
    attached = call("load_file", operation_id=op, name="Notes.txt", data=encoded)
    assert attached["id"] == hashlib.sha256(raw).hexdigest()
    assert call("load_file", operation_id=op, name="Notes.txt", data=encoded) == attached
    call("load_file", operation_id=op, name="Other.txt", data=encoded, fails=True)
    assert call("read_file", id=attached["id"])["data"] == encoded
    partial = call("read_file", id=attached["id"], offset=2, length=4)
    assert base64.b64decode(partial["data"]) == raw[2:6] and partial["next_offset"] == 6
    call("read_file", id=attached["id"], offset=len(raw) + 1, fails=True)
    call("read_file", id="../tauris.db", fails=True)
    call("save_file", operation_id=operation(), name="../unsafe.txt", data=encoded, fails=True)
    call("load_file", operation_id=operation(), name="../unsafe.txt", data=encoded, fails=True)
    call("save_file", operation_id=operation(), name="Unsafe.exe", data=encoded, fails=True)
    chunk = call("read_source_chunk", id=source, offset=7, length=5)
    assert base64.b64decode(chunk["data"]) == b"sales" and chunk["offset"] == 12
    call("read_source_chunk", id=source, offset=9999, length=10, fails=True)
    for action, payload, expected in [
        ("export_source", dict(id=source), b"Annual sales total 125."),
        ("save_file", dict(name="Summary.txt", data=encoded), raw),
    ]:
        op = operation()
        result = call(action, operation_id=op, **payload)
        assert str(data) not in json.dumps(result)
        assert call(action, operation_id=op, **payload) == result
        assert [p.read_bytes() for p in (data / "exports").iterdir() if p.read_bytes() == expected] == [expected]
        assert not call("list_operations", operation_id=op)["items"]
    assert encoded not in json.dumps(call("list_operations", limit=50))


def check_history(workspace, doc, ui):
    call, write = workspace.call, workspace.write
    backup = operation()
    copy = call("create_backup", operation_id=backup)
    assert "path" not in copy
    assert call("create_backup", operation_id=backup) == copy
    names = call("list_backups")["items"]
    assert names.count(copy["name"]) == 1
    verified = call("verify_backup", name=copy["name"])
    assert verified["counts"]["documents"] >= 2
    call("verify_backup", name="../tauris.db", fails=True)
    op = operation()
    protection = call("protect_now", operation_id=op)
    assert protection["sequence"] >= 1
    assert call("protect_now", operation_id=op) == protection
    storage = call("recovery_storage")
    assert storage["history"] > 0 and storage["backups"] > 0
    history = call("list_recovery_points", limit=3)
    assert history["next_offset"] == len(history["items"]) == 3
    point = dict(branch=history["branch"], sequence=history["items"][0]["sequence"])
    preview = call("preview_point", **point)
    assert preview["counts"]["documents"] >= 2
    assert any(row["id"] == doc["id"] for row in preview["items"])
    # Enqueue each protected operation and confirm that none can apply
    # through MCP, even with the latest expected sequence.
    before = call("read_document", document_id=doc["id"])
    workspace.conflict("restore_point", expected_sequence=preview["expected_sequence"] - 1, **point)
    for action, args in [
        ("restore_item", dict(kind="document", id=doc["id"], current_revision=before["revision"], **point)),
        ("restore_point", point),
        ("restore_backup", dict(name=copy["name"])),
    ]:
        fresh = call("verify_backup", **args) if action == "restore_backup" else call("preview_point", **point)
        write(action, expected_sequence=fresh["expected_sequence"], **args)
        assert call("read_document", document_id=doc["id"]) == before
        assert ui("get_settings")["cloud_status"]["enabled"]


def check_schedule_draft(workspace):
    call, write = workspace.call, workspace.write
    draft = write("create_document", project_id="personal", title="Scheduled report", word_target=800)
    key = draft["id"]
    note = write("save_research_note", document_id=key, title="Report note", summary="Keep this evidence.")
    before = call("read_document", document_id=key)
    args = dict(document_id=key, project="Personal", title="Scheduled report", word_target=800,
                due_local="2099-05-30", timezone="Asia/Ho_Chi_Minh")
    workspace.conflict("create_deadline", **{**args, "title": "Stale report title"})
    assert call("get_document", document_id=key)["deadline_id"] is None
    saved = write("create_deadline", **args)
    assert saved["id"] == saved["document_id"] == key
    assert call("get_deadline", id=key)["due_local"] == args["due_local"]
    assert call("get_document", document_id=key)["deadline_id"] == key
    after = call("read_document", deadline_id=key)
    assert after["revision"] == before["revision"] and after["content"] == before["content"]
    assert [row["id"] for row in call("list_notes", deadline_id=key)["items"]] == [note["id"]]
    workspace.conflict("create_deadline", **args)


def check_workspace(workspace, data, item, source, doc, ui):
    call, write, many = workspace.call, workspace.write, workspace.many
    start = call("get_changes")
    day = "2099-04-01"
    initial = call("get_bootstrap", today=day)
    assert initial["today"]["day"] == day
    assert any(project["id"] == "personal" for project in initial["projects"])
    today = call("get_today", today=day)
    assert today["month"] == day and today["dots"] == initial["today"]["dots"]
    assert call("get_activity", deadline_id=item["id"])["items"]
    write("set_preferences", theme="dark")
    settings = call("get_settings")
    assert settings["theme"] == ui("get_settings")["theme"] == "dark"
    assert "path" not in settings and not ui("get_settings")["assistant"]
    call("set_preferences", operation_id=operation(), theme="system", assistant=True, fails=True)
    assert not ui("get_settings")["assistant"]

    # The standalone document and its parent were created by the offline queue.
    project = call("get_context")["focus"]["id"]
    write("save_project", id=project, name="Updated project", color="#345678")
    assert call("read_project", project_id=project)["project"]["color"] == "#345678"
    draft = call("list_items", kind="document", project_id=project, standalone=True)["items"][0]
    assert draft["title"] == "Offline report"
    workspace.conflict("update_document_info", id=draft["id"], original_title="Wrong title",
                       original_target=500, title="Discard this change", word_target=10)
    assert call("get_document", document_id=draft["id"])["title"] == draft["title"]
    check_files(workspace, data, source)

    entity, note, sheet = many([
        ("create_entity", dict(kind="topic", name="Case study", project_id=project)),
        ("save_research_note", dict(project_id=project, title="Review overview", summary="First draft")),
        ("create_sheet", dict(title="Proposal fixture", project_id=project, cells={"A1": {"raw": "15"}})),
    ])
    eid, nid, sid = entity["id"], note["id"], sheet["id"]
    many([
        ("tag_entity", dict(kind="note", id=nid, entity_id=eid)),
        ("update_entity", dict(id=eid, revision=entity["revision"], name="New case study")),
        ("update_research_note", dict(id=nid, revision=note["revision"], title="Review overview",
                                      summary="Updated summary")),
    ])
    notes = call("list_notes", project_id=project, query="Review overview")["items"]
    assert len(notes) == 1 and notes[0]["summary"] == "Updated summary", notes
    assert notes[0]["revision"] == note["revision"] + 1
    assert call("get_evidence", evidence_id=note["evidence_id"])["summary"] == "First draft"
    tags = call("list_entity_tags_batch", kind="note", ids=[nid])
    assert tags[nid][0]["id"] == eid and tags[nid][0]["name"] == "New case study"
    assert call("entity_deletion_info", id=eid)["items"] >= 1
    write("untag_entity", kind="note", id=nid, entity_id=eid)
    assert call("list_entity_tags_batch", kind="note", ids=[nid])[nid] == []
    newer = call("search_entities", live=True, query="New case study")["items"][0]
    workspace.conflict("update_entity", id=eid, revision=entity["revision"], name="Stale")
    trash = write("trash_entity", id=eid, revision=newer["revision"])
    assert eid in {t["id"] for t in call("list_trashed_entities")["items"]}
    assert call("unavailable_entity_ids", ids=[eid])["items"] == [eid]
    restored = write("restore_entity", id=eid, revision=trash["revision"])
    assert call("unavailable_entity_ids", ids=[eid])["items"] == []
    trash = write("trash_entity", id=eid, revision=restored["revision"])
    write("purge_entity", id=eid, revision=trash["revision"])
    assert eid in {t["id"] for t in call("list_trashed_entities")["items"]}
    assert write("reindex_entities")["queued"]

    issue = call("list_issues", project_id="personal")["items"][0]
    changed = write("update_issue", id=issue["id"], revision=issue["revision"], status="in_review")
    assert call("get_issue_context", id=issue["id"])["status"] == "in_review"
    workspace.conflict("delete_issue", id=issue["id"], revision=issue["revision"])
    session_dates = {"from": "2099-04-27", "to": "2099-04-29"}
    session = call("list_work_sessions", **session_dates)["items"][0]
    many([("delete_issue", dict(id=issue["id"], revision=changed["revision"])),
          ("delete_work_session", dict(id=session["id"]))])
    assert issue["id"] not in {x["id"] for x in call("list_issues", project_id="personal")["items"]}
    assert call("list_work_sessions", **session_dates)["items"] == []

    # The expanded write names must keep the existing local review boundary.
    document_id = draft["id"]
    revision = call("get_document", document_id=document_id)["revision"]
    assert call("list_revisions", document_id=document_id)["items"][0]["revision"] == revision
    grid = call("get_sheet", id=sid)
    assert grid["cells"]["A1"]["raw"] == "15"
    proposal, edit = many([
        ("save_document", dict(document_id=document_id, revision=revision, mode="append", text="Pending text")),
        ("save_sheet", dict(id=sid, revision=grid["revision"], changes={"A1": "16"})),
    ])
    proposals = call("list_suggestions", document_id=document_id)["items"]
    changes = call("list_sheet_suggestions", id=sid)["items"]
    assert proposals[0]["id"] == proposal["id"] and proposals[0]["text"] == "Pending text"
    assert changes[0]["id"] == edit["id"] and changes[0]["changes"]["A1"] == "16"
    current = call("get_deadline", id=item["id"], live=True)
    many([
        ("review_suggestion", dict(document_id=document_id, id=proposal["id"], accept=True)),
        ("review_sheet_suggestion", dict(id=sid, suggestion_id=edit["id"], revision=grid["revision"], accept=True)),
        ("undo_deadline", dict(id=item["id"], revision=current["revision"])),
    ])
    assert call("list_suggestions", document_id=document_id)["items"] == proposals
    assert call("list_sheet_suggestions", id=sid)["items"] == changes
    assert call("get_sheet", id=sid)["cells"]["A1"]["raw"] == "15"
    assert call("get_document", document_id=document_id)["revision"] == revision
    assert call("get_deadline", id=item["id"], live=True)["status"] == "completed"
    disposable = write("create_sheet", title="Discard", project_id=project, cells={})
    write("delete_sheet", id=disposable["id"], revision=disposable["revision"])
    assert disposable["id"] not in {s["id"] for s in call("list_sheets", project_id=project)["items"]}
    assert call("get_changes") != start
    check_schedule_draft(workspace)
    check_history(workspace, doc, ui)
    reviews = ui("list_cloud_reviews")
    assert {row["action"] for row in reviews} == REVIEW - {"save_document", "save_sheet"}
    assert {row["review_id"] for row in reviews} == workspace.pending_reviews.keys()
    for review in reviews:
        expected = workspace.pending_reviews[review["review_id"]]
        assert all(review[key] == value for key, value in expected.items()), review
    call("list_cloud_reviews", fails=True)
    call("decide_cloud_review", review_id=reviews[0]["review_id"], approve=True, fails=True)
    assert ui("list_cloud_reviews") == reviews
    assert str(data) not in json.dumps(call("list_operations", limit=50))
    print("Expanded desktop workspace tools passed with protected operations left pending local review.")
