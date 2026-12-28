import type { Tool } from '@modelcontextprotocol/sdk/types.js'
import { z } from 'zod'
import desktop from './desktop-tools.json'

// The tauris-mcp binary and the desktop's cloud dispatcher use the same Rust
// types. The Rust test compares their complete serialized catalog to this file.
export const queued = new Map([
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
export const catalog = structuredClone(desktop as unknown as Tool[]).map((tool) => {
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
    if (name === 'save_research_note') tool.description += ' For a standalone note use project_id personal.'
    if (name === 'bulk_create_entities')
      tool.description +=
        ' Requires an updated desktop. Use get_operation_status with live=true after sync for permanent IDs. Keep the whole request under 192 KiB.'
  } else if (offline[name]) {
    tool.description = offline[name]
  } else {
    tool.description += ' Requires Tauris running with cloud sync enabled.'
    if (name === 'import_source')
      tool.description +=
        ' If the client times out, the import may still finish. Check get_operation_status with live=true and retry only with the same operation_id.'
  }
  if (!tool.annotations?.readOnlyHint) {
    inputSchema.properties!.operation_id = {
      type: 'string',
      format: 'uuid',
      description: 'Fresh UUID per write. Reuse only to retry identical input.'
    }
  }
  return tool
})

// Compile just the schema requested on a cold Worker. Nested types, enums,
// maps, required fields and unknown-field rejection come from the catalog.
const parsers = new Map<string, z.ZodType>()
export function parse(tool: Tool, input: Record<string, unknown>) {
  let schema = parsers.get(tool.name)
  if (!schema) {
    schema = z.fromJSONSchema(tool.inputSchema as z.core.JSONSchema.JSONSchema)
    parsers.set(tool.name, schema)
  }
  const parsed = schema.parse(input) as Record<string, unknown>
  return Object.fromEntries(Object.entries(parsed).filter(([, v]) => v != null))
}
