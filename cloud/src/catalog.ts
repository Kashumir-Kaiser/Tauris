import type { Tool } from '@modelcontextprotocol/sdk/types.js'
import { z } from 'zod'
import desktop from './desktop-tools.json'

// The tauris-mcp binary and the desktop's cloud dispatcher use the same Rust
// types. The Rust test compares their complete serialized catalog to this file.
export const queued = new Map([
  ['create_entity', 'entity_id'],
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
    'List synced and pending deadlines. Use query for title search. Only synced revisions can be changed.',
  get_deadline:
    'Read synced schedule metadata by UUID or pending: ID. For the complete saved record request live=true with Tauris running.',
  search_entities:
    'Search synced and queued names, aliases and symbols. Use a returned pending: ID in entity_ids to link a new research note before sync.',
  get_operation_status:
    'Check cloud receipts by operation_id or group_id, or a local receipt when connected. Specify exactly one ID.'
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
  } else if (offline[name]) {
    tool.description = offline[name]
  } else {
    tool.description += ' Requires Tauris running with cloud sync enabled.'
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
