//! Cloud workspace grant. The existing stdio and OAuth grants stay narrower.
use super::*;

macro_rules! input {
    ($name:ident { $($key:ident : $field:ty),* $(,)? }) => {
        #[derive(Deserialize, Serialize, JsonSchema)]
        #[serde(deny_unknown_fields)]
        struct $name { $($key: $field),* }
    };
}
macro_rules! write_input {
    ($name:ident { $($key:ident : $field:ty),* $(,)? }) => {
        input!($name { operation_id:String, group_id:Option<String>, $($key:$field),* });
    };
}
input!(Bootstrap { counts:Option<bool>,today:Option<String>,month:Option<String>,resume:Option<String> });
input!(Today { today:String,month:Option<String>,resume:Option<String>,dots_only:Option<bool> });
input!(Activity {deadline_id:Option<String>});
input!(Batch {kind:String,ids:Vec<String>});
input!(Ids {ids:Vec<String>});
input!(Draft {
    document_id: String
});
input!(Revisions {document_id:String,limit:Option<u16>,offset:Option<u32>});
input!(Chunk {id:String,offset:Option<u64>,length:Option<u32>});
input!(Points {branch:Option<String>,at_ms:Option<i64>,limit:Option<u16>,offset:Option<u32>});
input!(Preview {branch:Option<String>,sequence:Option<u64>,at_ms:Option<i64>,query:Option<String>,offset:Option<u32>});
input!(Verify {name:String,query:Option<String>,offset:Option<u32>});
write_input!(Action {});
write_input!(Target { id: String });
write_input!(CheckRevision {
    id: String,
    revision: u64
});
write_input!(NewDraft {project_id:String,title:String,word_target:Option<u32>});
write_input!(Bookmark {project_id:String,title:Option<String>,url:String});
write_input!(EditEntity {id:String,revision:u64,kind:Option<EntityKind>,name:Option<String>,symbol:Option<String>,exchange:Option<String>,aliases:Option<Vec<String>>});
write_input!(EditIssue {id:String,revision:u64,file_revision:Option<u64>,status:Option<IssueStatus>,body:Option<String>,segments:Option<Vec<Segment>>,range:Option<String>,links:Option<Vec<Support>>});
write_input!(EditNote {id:String,revision:u64,title:String,author:Option<String>,published:Option<String>,url:Option<String>,locator:Option<String>,quote:Option<String>,summary:Option<String>,tags:Option<Vec<String>>});
write_input!(ReviewDocument {
    document_id: String,
    id: String,
    accept: bool
});
write_input!(ReviewSheet {
    id: String,
    revision: u64,
    suggestion_id: String,
    accept: bool
});
write_input!(Theme { theme: String });
write_input!(FileData {
    name: String,
    data: String
});
write_input!(RestoreItem {kind:String,id:String,branch:Option<String>,sequence:u64,expected_sequence:u64,current_revision:Option<u64>});
write_input!(RestorePoint {branch:Option<String>,sequence:u64,expected_sequence:u64});
write_input!(RestoreBackup {
    name: String,
    expected_sequence: u64
});

pub(super) fn tools() -> Vec<Endpoint> {
    use Access::*;
    vec![
        endpoint::<Bootstrap>("get_bootstrap",Read,"Read workspace projects, optional counts, focus and optional Today panel. Omit today to skip the panel."),
        endpoint::<Today>("get_today",Read,"Read the dashboard for a local YYYY-MM-DD date. Include a date in month for calendar dots."),
        endpoint::<Activity>("get_activity",Read,"Read the last 100 activity events, optionally for one deadline."),
        endpoint::<Empty>("get_changes",Read,"Read the latest local activity sequence number."),
        endpoint::<Empty>("get_settings",Read,"Read theme and access switches. Credentials and local paths are excluded."),
        endpoint::<Theme>("set_preferences",Update,"Change the desktop theme to light, dark or system. Access switches stay local."),
        endpoint::<Entities>("list_trashed_entities",Read,"Page through recoverable entities in Trash, optionally filtered by kind and query."),
        endpoint::<ById>("entity_deletion_info",Read,"Inspect references affected by trashing this entity."),
        endpoint::<Ids>("unavailable_entity_ids",Read,"Find missing or trashed entity IDs among the supplied IDs."),
        endpoint::<Batch>("list_entity_tags_batch",Read,"List all manual and automatic tags for up to 80 note IDs. Set kind to note."),
        endpoint::<EditEntity>("update_entity",Update,"Update selected fields of a research entity at its saved revision. Supply the complete desired alias list when changing aliases."),
        endpoint::<TagEntity>("untag_entity",Update,"Remove a manual tag. Automatic mentions remain."),
        endpoint::<Action>("reindex_entities",Update,"Schedule a local rebuild of automatic entity mentions."),
        endpoint::<CheckRevision>("trash_entity",Update,"Move one entity at its current revision to recoverable Trash on explicit request."),
        endpoint::<CheckRevision>("restore_entity",Update,"Restore one trashed entity at its current revision."),
        endpoint::<CheckRevision>("purge_entity",Update,"Request permanent removal of one trashed entity. Requires separate approval in Tauris."),
        endpoint::<EditIssue>("update_issue",Update,"Modify the text, anchor, supporting links or status of an issue at its current revision."),
        endpoint::<CheckRevision>("delete_issue",Update,"Delete an issue and its replies at the specified revision on explicit request."),
        endpoint::<Target>("delete_work_session",Update,"Cancel a scheduled work interval by session ID. Its deadline stays unchanged."),
        endpoint::<CheckRevision>("undo_deadline",Update,"Request undo of the latest deadline change. Only the owner can approve it locally."),
        endpoint::<NewDraft>("create_document",Create,"Create a standalone blank document in a project with an optional word target."),
        endpoint::<Draft>("get_document",Read,"Read document details, title, word target and saved revision."),
        endpoint::<Research>("list_notes",Read,"List notebook entries with optional project, document, source and text filters."),
        endpoint::<Revisions>("list_revisions",Read,"Page through a document's saved revisions. Use read_document to inspect one."),
        endpoint::<Draft>("list_suggestions",Read,"Inspect pending document suggestions before requesting a review."),
        endpoint::<Proposal>("save_document",Create,"Submit a revision-checked document change as a proposal for local review. Use the same fields as propose_document_edit."),
        endpoint::<ReviewDocument>("review_suggestion",Update,"Request acceptance or rejection of a document suggestion by ID. The owner confirms locally."),
        endpoint::<EditNote>("update_research_note",Update,"Revise a note's metadata, summary, quotation or tags while preserving the user's original body and earlier evidence."),
        endpoint::<ById>("get_sheet",Read,"Read the saved spreadsheet with cells, column widths and revision. Use read_sheet for ranges."),
        endpoint::<ById>("list_sheet_suggestions",Read,"Inspect pending proposals for a spreadsheet."),
        endpoint::<SheetProposal>("save_sheet",Create,"Submit revision-checked cell changes for desktop review, using the same fields as propose_sheet_edit."),
        endpoint::<ReviewSheet>("review_sheet_suggestion",Update,"Request acceptance or rejection of a spreadsheet suggestion. The owner confirms locally."),
        endpoint::<CheckRevision>("delete_sheet",Update,"Delete one spreadsheet at its current revision on explicit request."),
        endpoint::<Bookmark>("create_source",Create,"Add an HTTP or HTTPS bookmark to the project source library. Does not download a URL."),
        endpoint::<Chunk>("read_source_chunk",Read,"Read base64 bytes from an existing library source by ID and byte offset. Use small lengths."),
        endpoint::<Chunk>("read_file",Read,"Read a local Tauris attachment by its content ID. Optional byte offset and length. No local paths."),
        endpoint::<Target>("export_source",Create,"Save a local copy of an existing source in the Tauris exports directory."),
        endpoint::<FileData>("load_file",Create,"Store a small base64 data or document attachment locally and return its content ID. Use import_source for ChatGPT attachments."),
        endpoint::<FileData>("save_file",Create,"Export a small base64 document or data file into Tauris exports. Supply a filename only."),
        endpoint::<Empty>("list_backups",Read,"List local backup names. No backup files are transferred."),
        endpoint::<Points>("list_recovery_points",Read,"List saved recovery points by branch and time."),
        endpoint::<Empty>("recovery_storage",Read,"Read the local history and backup storage totals in bytes."),
        endpoint::<Preview>("preview_point",Read,"Preview item revisions and counts at a point in local history."),
        endpoint::<Verify>("verify_backup",Read,"Verify a named Tauris backup locally and return its preview."),
        endpoint::<Action>("create_backup",Create,"Create a manual local backup. Returns its name only."),
        endpoint::<Action>("protect_now",Create,"Flush outstanding local recovery history and check protection status."),
        endpoint::<RestoreItem>("restore_item",Update,"Request a single document, sheet or note restore from a previewed point. Requires local approval."),
        endpoint::<RestorePoint>("restore_point",Update,"Request a workspace restore to a previewed sequence. Requires local approval and pauses sync."),
        endpoint::<RestoreBackup>("restore_backup",Update,"Request a workspace restore from a verified backup. Requires local approval and pauses sync."),
    ]
}
