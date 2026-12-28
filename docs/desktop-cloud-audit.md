# Desktop commands and Cloud MCP

Tauris dispatches **130 distinct native commands**. Cloud MCP exposes **101** of those names plus the cloud-only `list_operations`, for **102 tools** after fresh authorization. The desktop UI calls 115 distinct names. Comparing only the older MCP catalog would have missed 59 additional workspace tools.

**29 native commands remain local**. Seven support file uploads or computed caches, four handle owner approval or emergency recovery, seven control the desktop, five manage the old Windows tunnel and six manage phone access. The last two tables identify each exception and ten transport routes separately.

## Reading the tables

- **Prior** means the tool name was already present in the 42-tool desktop catalog. The previous Cloud grant has those names plus `list_operations`. **Expanded** needs the new grant. The original seven-tool grant keeps `list_deadlines`, `get_deadline`, `create_deadline`, `update_deadline`, `create_sheet`, `propose_document_edit` and `list_operations` with its original narrower inputs. Refreshing a token keeps its grant.
- **Snapshot** can return synced metadata or queued receipts while the PC is off. Request `live=true` for the saved desktop result. A missing snapshot or an operation known only to the desktop can still require the PC.
- **Queue** accepts writes in D1 while the PC is off. The desktop applies or rejects them at sync. **Review** uses that queue and also requires confirmation in Tauris. For these requests an applied receipt means the proposal or approval request reached Tauris.
- **Live** reads and **Live write** actions need the paired desktop running with sync enabled. Requested data passes through Cloudflare. File bytes stay out of the D1 queue. Pending edits, notes and other write arguments can contain user text until acknowledged.

## Projects, maps and app state

| Desktop action and Cloud MCP name | Delivery | Grant | Behavior |
| --- | --- | --- | --- |
| `get_bootstrap`, `get_today` | Live | Expanded | Projects, focus, counts and dashboard data. The local workspace epoch is omitted. |
| `get_context`, `search_workspace` | Live | Prior | Current workspace context and cross-workspace item search. |
| `get_activity`, `get_changes` | Live | Expanded | Recent activity and the latest sequence number. |
| `get_settings` | Live | Expanded | Theme and access flags only. Local paths and credentials stay private. |
| `set_preferences` | Queue | Expanded | Theme only. Enabling or disabling MCP or cloud sync requires the owner. |
| `read_project`, `get_connections` | Live | Prior | The expanded grant adds `link_offset` to map reads and `limit` and `offset` to connection reads. |
| `list_items` | Live | Expanded | Find existing items to put on a project map. |
| `save_project`, `set_focus` | Queue | Expanded | Create or edit a project and change or clear focus. |
| `add_project_item`, `bulk_add_project_items` | Queue | Expanded | Use `project_id` of `personal` for the Personal map. Supply an item kind and ID, with optional layout. A batch accepts 1–100 items. |
| `save_position`, `remove_project_item` | Queue | Expanded | Change layout, group, label or pin, or remove membership while keeping the item. |
| `link_items` | Queue | Prior | Link two items. A link alone does not put either on a map. |
| `bulk_link_items`, `unlink_items` | Queue | Expanded | Create 1–100 links or remove a specified link. |

## Deadlines, work and issues

| Desktop action and Cloud MCP name | Delivery | Grant | Behavior |
| --- | --- | --- | --- |
| `list_deadlines`, `get_deadline` | Snapshot | Prior | Synced schedule metadata and pending changes. Full records require a live read. |
| `create_deadline` | Queue | Prior | The expanded grant also accepts `document_id` to schedule an existing draft. |
| `update_deadline` | Queue | Prior | Edit or complete an open deadline at its current revision. Archiving, trashing and reopening remain owner actions. |
| `undo_deadline` | Review | Expanded | Request undo at the indicated revision. |
| `list_reminders`, `list_work_sessions` | Live | Prior | Read reminder rules and work intervals. Desktop notifications need Tauris running. |
| `schedule_work_session` | Queue | Prior | Add a work interval. |
| `delete_work_session` | Queue | Expanded | Remove the specified work session. |
| `list_issues`, `get_issue_context` | Live | Prior | Read issues, replies and supporting links. |
| `create_issue`, `reply_to_issue` | Queue | Prior | Open or reply to an issue. |
| `update_issue`, `delete_issue` | Queue | Expanded | Edit, resolve, reopen or delete an issue at its current revision. |

## Entities and research

| Desktop action and Cloud MCP name | Delivery | Grant | Behavior |
| --- | --- | --- | --- |
| `search_entities` | Snapshot | Prior | Search synced names, aliases and tickers plus pending single creations. |
| `get_entity_context`, `list_entity_tags`, `suggest_entities` | Live | Prior | Explore related items, tags and suggestions. |
| `list_entity_tags_batch`, `unavailable_entity_ids` | Live | Expanded | Inspect multiple items or detect unavailable IDs. |
| `create_entity`, `bulk_create_entities`, `tag_entity` | Queue | Prior | Create entities individually or in batches of 1–100, or tag an item. Wait for permanent IDs before linking batch results. |
| `update_entity`, `untag_entity`, `reindex_entities` | Queue | Expanded | Edit an entity, remove a tag or refresh the index. |
| `list_trashed_entities`, `entity_deletion_info` | Live | Expanded | Inspect trash and deletion impact. |
| `trash_entity`, `restore_entity` | Queue | Expanded | Move an entity into or out of trash. |
| `purge_entity` | Review | Expanded | Ask the owner to approve permanent deletion. |
| `search_research`, `get_research_trail`, `get_evidence`, `list_source_notes` | Live | Prior | Search notes and follow evidence and source references. |
| `list_notes` | Live | Expanded | Filter notebook entries by project, document, source or query. |
| `save_research_note` | Queue | Prior | Create a research note, optionally connected to other items. |
| `update_research_note` | Queue | Expanded | Revise an existing note with an ID and revision. |

## Documents and sheets

| Desktop action and Cloud MCP name | Delivery | Grant | Behavior |
| --- | --- | --- | --- |
| `create_document`, `update_document_info` | Queue | Expanded | Create a draft, or change its title and word target with original values checked. |
| `read_document` | Live | Prior | Read outlines, blocks or an earlier saved revision. |
| `get_document`, `list_revisions`, `list_suggestions` | Live | Expanded | Read draft details, revision history and proposals. |
| `propose_document_edit` | Review | Prior | Submit a revision-checked text proposal. |
| `save_document` | Review | Expanded | Uses the proposal format. Direct replacement of the editor's local document structure remains local. |
| `review_suggestion` | Review | Expanded | Request acceptance or rejection. The owner decides in Tauris. |
| `list_sheets`, `read_sheet` | Live | Prior | List sheets or read ranges, with locally computed values when available. |
| `get_sheet`, `list_sheet_suggestions` | Live | Expanded | Inspect a saved sheet and its proposals. |
| `create_sheet` | Queue | Prior | Create a sheet with optional starting cells. |
| `propose_sheet_edit` | Review | Prior | Propose changes to 1–500 cells. |
| `save_sheet`, `review_sheet_suggestion` | Review | Expanded | Submit cell changes or request a proposal decision. Full workbook and layout replacement remains local. |
| `delete_sheet` | Queue | Expanded | Delete the specified sheet at its current revision. |

## Sources, files and recovery

| Desktop action and Cloud MCP name | Delivery | Grant | Behavior |
| --- | --- | --- | --- |
| `list_sources`, `search_sources`, `read_source`, `get_source_passage`, `read_source_image` | Live | Prior | Browse the source library, text, passages and rendered images. |
| `create_source` | Queue | Expanded | Add an HTTP or HTTPS bookmark without downloading its contents. |
| `import_source` | Live write | Prior | Import a user-provided ChatGPT attachment into a project. |
| `read_source_chunk`, `read_file` | Live | Expanded | Read bytes by source or attachment ID and range. Arbitrary local paths are excluded. |
| `export_source`, `load_file`, `save_file` | Live write | Expanded | Export a source locally, attach supported small files or export them by safe filename. |
| `get_recovery_status` | Live | Prior | Inspect protection status with private diagnostics removed. |
| `list_backups`, `list_recovery_points`, `recovery_storage` | Live | Expanded | Inspect backup metadata, history and storage use. |
| `preview_point`, `verify_backup` | Live | Expanded | Preview a restore or check a backup on the desktop. |
| `create_backup`, `protect_now` | Live write | Expanded | Create a local backup or flush protection history. Archive contents stay on the PC. |
| `restore_item`, `restore_point`, `restore_backup` | Review | Expanded | Request a restore with sequence checks. A full restore pauses sync. |
| `get_operation_status` | Snapshot | Prior | Inspect an operation or group. Request live results for complete saved receipts. |
| `list_operations` | Cloud | All | Cloud-only queue history, filtered by grant. |

## Local exceptions

| Desktop command | Category | Grant | Reason and related tool |
| --- | --- | --- | --- |
| `begin_source_upload`, `append_source_chunk`, `finish_source_upload`, `cancel_source_upload` | Helper | Local | These four steps manage a temporary local upload. `import_source` handles ChatGPT attachments in one request. |
| `index_source`, `save_source_image` | Helper | Local | The desktop extracts search text and renders trusted previews. Use `search_sources` and `read_source_image` to read the results. |
| `cache_sheet_values` | Helper | Local | The spreadsheet engine computes and caches values. `read_sheet` can request recalculation when the app is open. |
| `list_cloud_reviews`, `decide_cloud_review` | Owner | Local | The owner controls the approval inbox. A remote caller cannot approve its own requests. Use `get_operation_status` for delivery. |
| `emergency_status`, `emergency_restore` | Owner | Local | Recovery-only mode disables MCP. Live recovery tools above require a healthy running workspace. |
| `initial_target`, `show_when_ready`, `hide_window`, `quit_app` | Desktop | Local | Handle launch links, window visibility and application lifetime on this device. |
| `native_status`, `set_autostart`, `test_notification` | Desktop | Local | Inspect desktop integration, manage sign-in startup or test the OS notification service. |
| `chatgpt_status`, `chatgpt_connect`, `chatgpt_disconnect`, `chatgpt_repair`, `chatgpt_test` | Tunnel | Local | Manage the separate Windows tunnel and its credentials. Cloud MCP operates independently. |
| `phone_status`, `phone_enable`, `phone_pair`, `phone_cancel`, `phone_approve`, `phone_revoke` | Phone | Local | Manage the LAN listener, invitations and trusted devices. Only the desktop owner can change access. |

## Transport routes

| Route or message | Category | Grant | Purpose |
| --- | --- | --- | --- |
| `/api`, `/changes` | Protocol | Local | The optional web host dispatches user commands and streams changes. The equivalent MCP operations are listed above. |
| `/phone/v1/pair`, `/phone/v1/manifest` | Protocol | Local | Phone pairing and sync inventory use the phone's own access model. |
| `/phone/v1/deadlines`, `/phone/v1/documents/{id}`, `/phone/v1/sheets/{id}`, `/phone/v1/images/{id}` | Protocol | Local | A paired phone receives filtered read-only data. MCP reads use the corresponding deadline, document, sheet and attachment tools. |
| `ping`, `sync` | Protocol | Local | The relay checks that the desktop is still present or wakes its sync loop. These messages carry no user command. |

## Regression check

Run `python3 tests/test_desktop_cloud_audit.py` from the repository root. It reads the native command dispatchers, frontend call sites, both desktop catalogs, the Worker delivery lists and these tables. A missing or stale name fails the test. This is an inventory check. The Cloud smoke test exercises the RPCs against a running Worker and a disposable workspace.

## Verification for Windows 1.1.3

The 1.1.3 test run used synthetic records, local HTTPS, Wrangler, D1, KV, a Durable Object and a real desktop service process with local MCP off. The [Windows build](https://github.com/Kashumir-Kaiser/Tauris/actions/runs/52253888589) runs separately. The checks do not access a personal deployment.

| Check | Observed result |
| --- | --- |
| Cloud tool calls | All 102 succeeded with valid inputs. All 536 invalid inputs were rejected, including unexpected properties, missing or null required fields and invalid write IDs. |
| Desktop stopped | Five reads returned snapshots or receipts. All 44 queueable writes accepted retries with the same IDs. Restarted Tauris applied the writes or recorded the requested local review. All 53 live tools reported that the desktop was offline. |
| Personal map | Verified 677 member IDs, their layout and all 676 requested links over MCP, including a hub with 350 connections. A separate native fixture checked 677 entities, 677 notes and 1,353 links after reopening the database. |
| Owner review | Desktop checks exercised acceptance, dismissal, duplicate decisions, stale previews, restoring one document and restoring a workspace from a backup or recovery point. |
| Upgrade | The previous Worker and the updated Worker ran in sequence using the same local D1 and KV stores. An earlier grant retained its access, a pending entity survived, and the new grant placed that entity on Personal. |
| Local adapter | All 42 tools passed. All 178 invalid inputs were rejected. |
