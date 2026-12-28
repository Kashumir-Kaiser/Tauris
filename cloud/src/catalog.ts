import type { Tool } from '@modelcontextprotocol/sdk/types.js'
import { z } from 'zod'
import desktop from './desktop-tools.json'
import previous from './desktop-tools-v4.json'

// Rust tests compare the current desktop catalog with its bundled JSON snapshot.
// The desktop's cloud dispatcher handles the expanded tools after owner consent.
export const queued = new Map([
  ['save_project', 'project_id'],
  ['add_project_item', ''],
  ['bulk_add_project_items', ''],
  ['bulk_link_items', ''],
  ['remove_project_item', ''],
  ['save_position', ''],
  ['set_focus', ''],
  ['unlink_items', ''],
  ['update_document_info', ''],
  ['create_document', 'document_id'],
  ['create_source', 'source_id'],
  ['update_entity', ''],
  ['untag_entity', ''],
  ['reindex_entities', ''],
  ['trash_entity', ''],
  ['restore_entity', ''],
  ['update_issue', ''],
  ['delete_issue', ''],
  ['delete_work_session', ''],
  ['delete_sheet', ''],
  ['update_research_note', ''],
  ['save_document', ''],
  ['save_sheet', ''],
  ['review_suggestion', ''],
  ['review_sheet_suggestion', ''],
  ['set_preferences', ''],
  ['purge_entity', ''],
  ['undo_deadline', ''],
  ['restore_item', ''],
  ['restore_point', ''],
  ['restore_backup', ''],
  ['create_entity', 'entity_id'],
  ['bulk_create_entities', ''],
  ['tag_entity', ''],
  ['link_items', ''],
  ['create_issue', 'issue_id'],
  ['reply_to_issue', ''],
  ['create_deadline', 'deadline_id'],
  ['update_deadline', ''],
  ['schedule_work_session', 'session_id'],
  ['propose_document_edit', ''],
  ['create_sheet', 'sheet_id'],
  ['propose_sheet_edit', ''],
  ['save_research_note', 'note_id']
])

export const localReview = new Set([
  'save_document',
  'save_sheet',
  'review_suggestion',
  'review_sheet_suggestion',
  'purge_entity',
  'undo_deadline',
  'restore_item',
  'restore_point',
  'restore_backup',
  'propose_document_edit',
  'propose_sheet_edit'
])
export const liveWrites = new Set([
  'import_source',
  'export_source',
  'load_file',
  'save_file',
  'create_backup',
  'protect_now'
])

const offline: Record<string, string> = {
  list_deadlines:
    'List synced and pending deadlines. Defaults to 20 open deadlines. Use status=all to include completed and archived deadlines. Use query for title search.',
  get_deadline:
    'Read synced schedule metadata by UUID or pending: ID. For the complete saved record request live=true with Tauris running.',
  search_entities:
    'Search synced and queued names, aliases and symbols by prefix, including @{name} and $exchange:symbol. Only single creations have pending: IDs. Wait for bulk sync before linking those rows.',
  get_operation_status:
    'Check a cloud receipt by operation_id or group_id. Use live=true for saved results. With operation_id, origin=local requests the original local receipt even if a cloud write used the same UUID.'
}
function adapt(tool: Tool) {
  const { name, inputSchema } = tool
  inputSchema.properties ??= {}
  if (offline[name]) {
    inputSchema.properties.live = {
      type: 'boolean',
      description:
        'Request the saved records directly from the running desktop, excluding any pending operations.'
    }
  }
  if (queued.has(name)) {
    const omit = name === 'create_sheet' ? 'cells' : name === 'propose_document_edit' ? 'mode' : ''
    inputSchema.required = inputSchema.required?.filter((k) => k !== omit)
    tool.description += ' Queued until desktop sync. Check list_operations for application or conflict.'
    if (localReview.has(name))
      tool.description +=
        ' Applied means the review request is saved. The underlying change still requires local confirmation.'
    if (name === 'save_research_note') tool.description += ' For a standalone note use project_id personal.'
    if (name === 'bulk_create_entities')
      tool.description +=
        ' Requires an updated desktop. Use get_operation_status with live=true after sync for permanent IDs. Keep the whole request under 192 KiB.'
  } else if (offline[name]) {
    tool.description = offline[name]
  } else {
    tool.description += ' Requires Tauris running with cloud sync enabled.'
    if (liveWrites.has(name))
      tool.description +=
        ' If the client times out, the operation may still finish. Check get_operation_status with live=true and retry only with the same operation_id.'
  }
  if (!tool.annotations?.readOnlyHint) {
    inputSchema.properties!.operation_id = {
      type: 'string',
      format: 'uuid',
      description: 'Fresh UUID per write. Reuse only to retry identical input.'
    }
  }
  return tool
}

// Preserve the exact schemas for existing grants, even when a tool with
// the same name accepts new arguments on an upgraded desktop.
export const catalog = structuredClone(desktop as unknown as Tool[]).map(adapt)
export const priorCatalog = structuredClone(previous as unknown as Tool[]).map(adapt)
const prior = new Map(priorCatalog.map((t) => [t.name, t]))
export function needsWorkspace(name: string, args: Record<string, unknown>) {
  const old = prior.get(name)
  return !old || Object.keys(args).some((key) => !Object.hasOwn(old.inputSchema.properties!, key))
}

// Compile just the schema requested on a cold Worker. Nested types, enums,
// maps, required fields and unknown-field rejection come from the catalog.
const parsers = new WeakMap<Tool, z.ZodType>()
export function parse(tool: Tool, input: Record<string, unknown>) {
  let schema = parsers.get(tool)
  if (!schema) {
    schema = z.fromJSONSchema(tool.inputSchema as z.core.JSONSchema.JSONSchema)
    parsers.set(tool, schema)
  }
  const parsed = schema.parse(input) as Record<string, unknown>
  return Object.fromEntries(Object.entries(parsed).filter(([, v]) => v != null))
}
