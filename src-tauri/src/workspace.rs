//! Extra actions are available only through the explicitly enrolled workspace protocol.
use super::*;
pub(crate) const LIVE_WRITES: &[&str] = &[
    "export_source",
    "save_file",
    "load_file",
    "create_backup",
    "protect_now",
];
pub(crate) const EXTRA: &[&str] = &[
    "list_items",
    "save_project",
    "add_project_item",
    "bulk_add_project_items",
    "bulk_link_items",
    "save_position",
    "remove_project_item",
    "unlink_items",
    "set_focus",
    "update_document_info",
    "get_bootstrap",
    "get_today",
    "get_activity",
    "get_changes",
    "get_settings",
    "set_preferences",
    "list_trashed_entities",
    "entity_deletion_info",
    "unavailable_entity_ids",
    "list_entity_tags_batch",
    "update_entity",
    "untag_entity",
    "reindex_entities",
    "trash_entity",
    "restore_entity",
    "purge_entity",
    "update_issue",
    "delete_issue",
    "delete_work_session",
    "undo_deadline",
    "create_document",
    "get_document",
    "list_notes",
    "list_revisions",
    "list_suggestions",
    "save_document",
    "review_suggestion",
    "update_research_note",
    "get_sheet",
    "list_sheet_suggestions",
    "save_sheet",
    "review_sheet_suggestion",
    "delete_sheet",
    "create_source",
    "read_source_chunk",
    "read_file",
    "export_source",
    "load_file",
    "save_file",
    "list_backups",
    "list_recovery_points",
    "recovery_storage",
    "preview_point",
    "verify_backup",
    "create_backup",
    "protect_now",
    "restore_item",
    "restore_point",
    "restore_backup",
];

const REVIEW: &[&str] = &[
    "review_suggestion",
    "review_sheet_suggestion",
    "purge_entity",
    "undo_deadline",
    "restore_item",
    "restore_point",
    "restore_backup",
];
pub(super) fn approval(action: &str) -> bool {
    REVIEW.contains(&action)
}
pub(super) fn request_review(db: &Connection, action: &str, a: &Value) -> Result<Value> {
    // Keep the original, closed typed request on the owner's machine. A
    // delivered request is deliberately distinct from an approved operation.
    let mut request = a.clone();
    request.as_object_mut().unwrap().remove("operation_id");
    ensure!(approval(action), "Unexpected review action");
    if let Some(expected) = request.get("expected_sequence") {
        ensure!(
            expected.as_i64() == Some(journal::head(db)?),
            "Preview recovery again"
        );
    }
    let matches_target = match action {
        "purge_entity" => db.prepare_cached("SELECT 1 FROM entities e JOIN entity_trash t ON t.entity_id=e.id WHERE e.id=? AND e.revision=?")?.exists(params![text(a,"id")?,a["revision"].as_i64()])?,
        "undo_deadline" => db.prepare_cached("SELECT 1 FROM deadlines WHERE id=? AND revision=?")?.exists(params![text(a,"id")?,a["revision"].as_i64()])?,
        "review_suggestion" => db.prepare_cached("SELECT 1 FROM edit_suggestions WHERE document_id=? AND id=? AND status='pending'")?.exists([text(a,"document_id")?,text(a,"id")?])?,
        "review_sheet_suggestion" => db.prepare_cached("SELECT 1 FROM sheet_suggestions WHERE sheet_id=? AND id=? AND revision=?")?.exists(params![text(a,"id")?,text(a,"suggestion_id")?,a["revision"].as_i64()])?,
        "restore_backup" => !files::name(a)?.is_empty(),
        _ => true,
    };
    ensure!(matches_target, "Review target changed or unavailable");
    if action == "restore_item" {
        ensure!(
            matches!(
                request["kind"].as_str(),
                Some("document" | "note" | "sheet")
            ),
            "Invalid item"
        );
        let revision: Option<i64> = db
            .query_row(
                "SELECT revision FROM catalog WHERE kind=? AND id=?",
                [text(a, "kind")?, text(a, "id")?],
                |r| r.get(0),
            )
            .optional()?;
        ensure!(
            request
                .get("current_revision")
                .is_none_or(|r| r == &json!(revision)),
            "Revision conflict. Preview the item again."
        );
        request["current_revision"] = json!(revision);
    }
    Ok(json!({"status":"awaiting_local_review","action":action,"request":request}))
}

pub(super) fn pending(db: &Connection, selected: Option<&str>) -> Result<Value> {
    let mut q = db.prepare_cached(
        "SELECT r.id,r.created_at,r.response,g.action FROM operation_receipts r
        JOIN operation_groups g ON g.id=r.id JOIN journal_head h ON h.branch=g.branch
        WHERE r.id LIKE 'cloud:%' AND (?1 IS NULL OR r.id=?1)
        AND json_extract(r.response,'$.status')='awaiting_local_review' ORDER BY r.rowid LIMIT 50",
    )?;
    let mut rows = q.query([selected])?;
    let mut results = Vec::new();
    while let Some(row) = rows.next()? {
        let mut v: Value = serde_json::from_str(row.get_ref(2)?.as_str()?)?;
        let action = row.get_ref(3)?.as_str()?;
        if !approval(action) || v["action"] != action {
            continue;
        }
        v["review_id"] = json!(row.get::<_, String>(0)?);
        v["created_at"] = json!(row.get::<_, String>(1)?);
        results.push(v);
    }
    Ok(Value::Array(results))
}

impl Store {
    // Only reachable from the desktop dispatcher. No review ID, action name,
    // approval flag or owner capability from a tool call can enter this route.
    pub(super) fn decide_review(&self, a: &Value) -> Result<Value> {
        let id = text(a, "review_id")?;
        let accept = a["approve"]
            .as_bool()
            .context("Choose approve or dismiss")?;
        let (action, mut request) = {
            let db = self.lock()?;
            recovery::check_epoch(&db, a)?;
            let tx = db.unchecked_transaction()?;
            let mut reviews = pending(&tx, Some(id))?;
            let mut item = reviews
                .get_mut(0)
                .context("Request is no longer pending")?
                .take();
            let action = text(&item, "action")?.to_owned();
            let mut request = item["request"].take();
            request["workspace_epoch"] = setting(&tx, "workspace_epoch")?;
            let state = if accept {
                "local_review_in_progress"
            } else {
                "declined_locally"
            };
            tx.execute("UPDATE operation_receipts SET response=json_set(response,'$.status',?1) WHERE id=?2",[state,id])?;
            journal::record(&tx, "decide_cloud_review", "user")?;
            tx.commit()?;
            (action, request)
        };
        if !accept {
            return Ok(json!({"status":"declined_locally"}));
        }
        let outcome = (|| -> Result<Value> {
            if action.starts_with("restore_") {
                // Claiming a review advances history. Pin an owner's fresh
                // preview to the new sequence and reject intervening edits.
                let db = self.read_lock()?;
                let current = journal::head(&db)?;
                ensure!(
                    a["preview_sequence"]
                        .as_i64()
                        .and_then(|n| n.checked_add(1))
                        == Some(current),
                    "Workspace changed. Preview again."
                );
                request["expected_sequence"] = json!(current);
                if action == "restore_item" && request.get("current_revision").is_none() {
                    request["current_revision"] = Value::Null;
                }
            }
            self.call(&action, request.clone(), "user")
        })();
        // A full restore changes branches and disables sync. Never modify
        // the newly restored workspace with the previous branch's receipt.
        if !(outcome.is_ok() && matches!(action.as_str(), "restore_backup" | "restore_point")) {
            let db = self.lock()?;
            recovery::check_epoch(&db, &request)?;
            let tx = db.unchecked_transaction()?;
            let state = if outcome.is_ok() {
                "approved_locally"
            } else {
                "awaiting_local_review"
            };
            tx.execute("UPDATE operation_receipts SET response=json_set(response,'$.status',?1) WHERE id=?2",[state,id])?;
            journal::record(&tx, "finish_cloud_review", "user")?;
            tx.commit()?;
        }
        outcome
    }

    // History readers take the archive gate before a database lock. A
    // preflight check and the epoch check inside manage_history cover restores.
    pub(super) fn cloud_history(&self, action: &str, mut a: Value, epoch: &str) -> Result<Value> {
        ensure!(self.cloud_enabled(), "Cloud sync is paused");
        a["workspace_epoch"] = json!(epoch);
        let write = LIVE_WRITES.contains(&action);
        let fingerprint = format!("{:x}", Sha256::digest(serde_json::to_vec(&(action, &a))?));
        let id = if write { text(&a, "operation_id")? } else { "" };
        if write {
            let db = self.read_lock()?;
            recovery::check_epoch(&db, &a)?;
            if let Some((saved, response)) = db
                .query_row(
                    "SELECT fingerprint,response FROM operation_receipts WHERE id=?",
                    [id],
                    |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)),
                )
                .optional()?
            {
                ensure!(saved == fingerprint, "Operation ID in use");
                return Ok(serde_json::from_str(&response)?);
            }
        }
        let mut value = self.manage_history(action, &a)?;
        if write {
            if action == "create_backup" {
                value =
                    json!({"name":value["name"],"secondary_warning":value["warning"].is_string()});
            } else if !value["error"].is_null() {
                value["error"] = json!("Check recovery in Tauris");
            }
            let db = self.lock()?;
            recovery::check_epoch(&db, &a)?;
            let tx = db.unchecked_transaction()?;
            tx.execute(
                "INSERT INTO operation_receipts VALUES(?,?,?,?)",
                params![id, fingerprint, value.to_string(), Utc::now().to_rfc3339()],
            )?;
            recovery::log_operation(&tx, id, action, a.get("group_id"))?;
            journal::record(&tx, action, "assistant")?;
            tx.commit()?;
        }
        Ok(value)
    }
}

pub(super) fn check_filename(a: &Value) -> Result<()> {
    let name = files::name(a)?;
    let ext = name
        .rsplit_once('.')
        .map(|(_, s)| s.to_ascii_lowercase())
        .unwrap_or_default();
    ensure!(
        name.len() <= 220
            && !name.chars().any(char::is_control)
            && matches!(
                ext.as_str(),
                "md" | "txt"
                    | "csv"
                    | "json"
                    | "pdf"
                    | "png"
                    | "jpeg"
                    | "jpg"
                    | "xlsx"
                    | "pptx"
                    | "docx"
                    | "srt"
                    | "vtt"
                    | "epub"
            ),
        "Unsupported file type"
    );
    Ok(())
}

pub(super) fn read_attachment(dir: &Path, db: &Connection, args: &Value) -> Result<Value> {
    use base64::{engine::general_purpose::STANDARD, Engine};
    use std::io::{Read, Seek, SeekFrom};
    let id = text(args, "id")?;
    let size: u64 = db.query_row("SELECT size FROM attachments WHERE id=?", [id], |r| {
        r.get(0)
    })?;
    let mut file = File::open(files::file_path(dir, id)?)?;
    let offset = args["offset"].as_u64().unwrap_or(0);
    let length = args["length"].as_u64().unwrap_or(64 * 1024);
    ensure!(
        offset <= size && (1..=1024 * 1024).contains(&length) && file.metadata()?.len() == size,
        "Invalid read range"
    );
    file.seek(SeekFrom::Start(offset))?;
    let mut bytes = vec![];
    file.take(length).read_to_end(&mut bytes)?;
    let next = offset + bytes.len() as u64;
    Ok(
        json!({"data":STANDARD.encode(bytes),"size":size,"offset":next,"next_offset":(next<size).then_some(next)}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use uuid::Uuid;

    struct Fixture {
        store: Store,
        _dir: tempfile::TempDir,
        epoch: String,
        catalog: mcp::Bridge,
    }
    impl Fixture {
        fn open() -> Result<Self> {
            let dir = tempfile::tempdir()?;
            let store = Store::open(dir.path())?;
            store.call("set_preferences", json!({"cloud_sync":true}), "user")?;
            let epoch = store.call("get_bootstrap", json!({}), "user")?["workspace_epoch"]
                .as_str()
                .unwrap()
                .to_owned();
            store.cloud.lock().unwrap().workspace = true;
            Ok(Self {
                store,
                epoch,
                catalog: mcp::Bridge::workspace(),
                _dir: dir,
            })
        }
        fn cloud(&self, name: &str, mut a: Value) -> Result<Value> {
            if !READ.contains(&name) || LIVE_WRITES.contains(&name) {
                a["operation_id"] = json!(Uuid::new_v4().to_string());
            }
            let (mut args, _) = self
                .catalog
                .prepare(name, a)
                .map_err(|e| anyhow::anyhow!(e.to_string()))?;
            if let Some(id) = args["operation_id"].as_str() {
                args["operation_id"] = json!(format!("cloud:{id}"));
            }
            self.store
                .call_scoped(name, args, "assistant", Some(&self.epoch))
        }
        fn pending(&self) -> Result<Value> {
            self.store.call("list_cloud_reviews", json!({}), "user")
        }
        fn decide(&self, accept: bool, sequence: &Value) -> Result<Value> {
            let pending = self.pending()?;
            assert_eq!(pending.as_array().unwrap().len(), 1);
            let choice = json!({"review_id":pending[0]["review_id"],"approve":accept,"preview_sequence":sequence,"workspace_epoch":self.epoch});
            assert!(self
                .store
                .call_scoped(
                    "decide_cloud_review",
                    choice.clone(),
                    "assistant",
                    Some(&self.epoch)
                )
                .is_err());
            let result = self
                .store
                .call("decide_cloud_review", choice.clone(), "user")?;
            assert!(self
                .store
                .call("decide_cloud_review", choice, "user")
                .is_err());
            assert_eq!(self.pending()?, json!([]));
            Ok(result)
        }
    }

    #[test]
    fn approvals_save_exact_changes_and_undo_only_on_local_confirmation() -> Result<()> {
        let f = Fixture::open()?;
        assert!(f
            .store
            .call_scoped(
                "set_preferences",
                json!({"assistant":true,"operation_id":"cloud:invalid"}),
                "assistant",
                Some(&f.epoch)
            )
            .is_err());
        assert!(!f.store.assistant_enabled());
        let doc = f.cloud(
            "create_document",
            json!({"title":"Draft","project_id":"personal"}),
        )?;
        let key = json!({"document_id":doc["id"]});
        let rev = f.cloud("get_document", key.clone())?["revision"].clone();
        let edit=f.cloud("save_document",json!({"document_id":doc["id"],"revision":rev,"mode":"append","text":"Cloud paragraph"}))?;
        let args = json!({"document_id":doc["id"],"id":edit["id"],"accept":true});
        f.cloud("review_suggestion", args.clone())?;
        f.decide(false, &Value::Null)?;
        assert_eq!(f.cloud("get_document", key.clone())?["revision"], rev);
        f.cloud("review_suggestion", args.clone())?;
        f.decide(true, &Value::Null)?;
        assert!(f
            .cloud("read_document", key)?
            .to_string()
            .contains("Cloud paragraph"));
        assert!(f.cloud("review_suggestion", args).is_err());
        let sheet = f.cloud(
            "create_sheet",
            json!({"title":"Example","project_id":"personal","cells":{"A1":{"raw":"5"}}}),
        )?;
        let edit = f.cloud(
            "save_sheet",
            json!({"id":sheet["id"],"revision":sheet["revision"],"changes":{"A1":"8"}}),
        )?;
        f.cloud("review_sheet_suggestion",json!({"id":sheet["id"],"suggestion_id":edit["id"],"revision":sheet["revision"],"accept":true}))?;
        f.decide(true, &Value::Null)?;
        assert_eq!(
            f.cloud("get_sheet", json!({"id":sheet["id"]}))?["cells"]["A1"]["raw"],
            "8"
        );
        let deadline = f.cloud(
            "create_deadline",
            json!({"title":"Reminder","due_local":"2099-03-03"}),
        )?;
        let id = deadline["id"].clone();
        let done = f.cloud(
            "update_deadline",
            json!({"id":id,"revision":deadline["revision"],"status":"completed"}),
        )?;
        f.cloud(
            "undo_deadline",
            json!({"id":id,"revision":done["revision"]}),
        )?;
        assert_eq!(
            f.cloud("get_deadline", json!({"id":id}))?["status"],
            "completed"
        );
        f.decide(true, &Value::Null)?;
        assert_eq!(f.cloud("get_deadline", json!({"id":id}))?["status"], "open");
        let entity = f.cloud("create_entity", json!({"name":"Disposable","kind":"topic"}))?;
        let trash = f.cloud(
            "trash_entity",
            json!({"id":entity["id"],"revision":entity["revision"]}),
        )?;
        f.cloud(
            "purge_entity",
            json!({"id":entity["id"],"revision":trash["revision"]}),
        )?;
        assert_eq!(
            f.cloud("list_trashed_entities", json!({}))?[0]["id"],
            entity["id"]
        );
        f.decide(true, &Value::Null)?;
        assert_eq!(f.cloud("list_trashed_entities", json!({}))?, json!([]));
        Ok(())
    }

    #[test]
    fn owner_rechecks_sequence_and_restores_one_item_or_whole_workspace() -> Result<()> {
        for action in ["restore_item", "restore_point", "restore_backup"] {
            let f = Fixture::open()?;
            let draft = f.cloud(
                "create_document",
                json!({"title":"Original","project_id":"personal"}),
            )?;
            let key = json!({"document_id":draft["id"]});
            let backup = f.cloud("create_backup", json!({}))?;
            f.cloud("protect_now", json!({}))?;
            let history = f.cloud("list_recovery_points", json!({"limit":2}))?;
            let (preview, target) = if action == "restore_backup" {
                ("verify_backup", json!({"name":backup["name"]}))
            } else {
                (
                    "preview_point",
                    json!({"branch":history["branch"],"sequence":history["items"][0]["sequence"]}),
                )
            };
            let doc = f.cloud("get_document", key.clone())?;
            let edit=f.cloud("save_document",json!({"document_id":draft["id"],"revision":doc["revision"],"mode":"append","text":"New text"}))?;
            f.cloud(
                "review_suggestion",
                json!({"document_id":draft["id"],"id":edit["id"],"accept":true}),
            )?;
            f.decide(true, &Value::Null)?;
            let mut request = target.clone();
            if action == "restore_item" {
                request["id"] = draft["id"].clone();
                request["kind"] = json!("document");
            }
            request["expected_sequence"] =
                f.cloud(preview, target.clone())?["expected_sequence"].clone();
            f.cloud(action, request)?;
            let stale = f.cloud(preview, target.clone())?;
            f.cloud("set_preferences", json!({"theme":"dark"}))?;
            assert!(f.decide(true, &stale["expected_sequence"]).is_err());
            assert!(f
                .cloud("read_document", key.clone())?
                .to_string()
                .contains("New text"));
            let fresh = f.cloud(preview, target)?;
            f.decide(true, &fresh["expected_sequence"])?;
            let restored = f.store.call("read_document", key, "user")?;
            assert!(!restored.to_string().contains("New text"));
            assert_eq!(f.store.cloud_enabled(), action == "restore_item");
        }
        Ok(())
    }
}
