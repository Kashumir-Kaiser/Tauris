import { expect, test, type Page } from '@playwright/test'

// The browser host deliberately has no pairing. Stub only the review inbox
// and its local previews so no fixture can restore the test workspace.
const pending = (action: string, request: Record<string, unknown>) => ({
  review_id: 'cloud:' + crypto.randomUUID(),
  action,
  request,
  status: 'awaiting_local_review',
  created_at: new Date().toISOString()
})
async function inbox(page: Page, rows: ReturnType<typeof pending>[], previews: Record<string, unknown>) {
  const decisions: Record<string, unknown>[] = []
  await page.route('**/api', async (route) => {
    const { action, args } = route.request().postDataJSON()
    if (action === 'list_cloud_reviews') return route.fulfill({ json: { result: rows } })
    if (action === 'decide_cloud_review') {
      const { operation_id, workspace_epoch, ...decision } = args
      decisions.push(decision)
      rows = rows.filter((row) => row.review_id !== args.review_id)
      return route.fulfill({
        json: { result: { status: args.approve ? 'approved_locally' : 'declined_locally' } }
      })
    }
    if (Object.hasOwn(previews, action)) return route.fulfill({ json: { result: previews[action] } })
    return route.continue()
  })
  await page.goto('/')
  const button = page.getByRole('button', { name: 'Cloud requests (' + rows.length + ')' })
  await button.click()
  const dialog = page.getByRole('dialog', { name: 'Cloud requests' })
  const approve = dialog.getByRole('button', { name: 'Approve' })
  const decline = dialog.getByRole('button', { name: 'Decline' })
  return { dialog, approve, decline, button, decisions }
}

test('preview proposals, reject a stale request, check purge impact and undo', async ({ page }) => {
  const doc = pending('review_suggestion', { document_id: 'draft', id: 'one', accept: true })
  const sheet = pending('review_sheet_suggestion', {
    id: 'plan',
    revision: 2,
    suggestion_id: 'two',
    accept: false
  })
  const gone = pending('review_suggestion', { document_id: 'draft', id: 'gone', accept: false })
  const purge = pending('purge_entity', { id: 'person', revision: 3 })
  const undo = pending('undo_deadline', { id: 'due', revision: 1 })
  const { button, dialog, approve, decline, decisions } = await inbox(page, [doc, sheet, gone, purge, undo], {
    list_suggestions: [{ id: 'one', revision: 1, mode: 'replace', original: 'Old line', text: 'New line' }],
    list_sheet_suggestions: [{ id: 'two', revision: 2, changes: { A1: '=SUM(B1:B3)', A2: '' } }],
    list_trashed_entities: [{ id: 'person', name: 'Sample entity', revision: 3 }],
    entity_deletion_info: { items: 6, projects: 2 },
    get_deadline: { title: 'Renew licence', due_local: '2028-01-02', project: 'Personal', revision: 1 }
  })
  await dialog.getByRole('button', { name: /Accept document edit/ }).click()
  await expect(dialog).toContainText('Old line')
  await expect(dialog).toContainText('New line')
  await dialog.getByRole('button', { name: 'Close' }).click()
  expect(decisions).toEqual([])
  await button.click()
  await dialog.getByRole('button', { name: /Accept document edit/ }).click()
  await approve.click()
  await dialog.getByRole('button', { name: /Reject spreadsheet edit/ }).click()
  await expect(dialog).toContainText('A1 → =SUM(B1:B3)')
  await expect(dialog).toContainText('A2 → Clear cell')
  await approve.click()
  await dialog.getByRole('button', { name: /Reject document edit/ }).click()
  await expect(dialog.getByRole('alert')).toContainText('no longer pending')
  await expect(approve).toBeDisabled()
  await decline.click()
  await dialog.getByRole('button', { name: /Permanently delete/ }).click()
  await expect(dialog).toContainText('Sample entity')
  await expect(dialog).toContainText('6 linked items · 2 projects')
  await expect(approve).toBeDisabled()
  await dialog.getByRole('checkbox').check()
  await approve.click()
  await dialog.getByRole('button', { name: /Undo a deadline/ }).click()
  await expect(dialog).toContainText('Renew licence')
  await expect(dialog).toContainText('moving this deadline to Trash')
  await decline.click()
  await expect(dialog).toHaveCount(0)
  await expect(page.getByRole('button', { name: /Cloud requests/ })).toHaveCount(0)
  expect(decisions).toEqual(
    [doc, sheet, gone, purge, undo].map((row) => ({
      review_id: row.review_id,
      approve: row !== gone && row !== undo
    }))
  )
})

for (const action of ['restore_item', 'restore_backup', 'restore_point']) {
  test(action + ' requires a verified local preview and explicit confirmation', async ({ page }) => {
    const row = pending(action, {
      expected_sequence: 2,
      ...(action === 'restore_backup' ? { name: 'backup.zip' } : { sequence: 1 }),
      ...(action === 'restore_item' ? { kind: 'note', id: 'memo', current_revision: 3 } : {})
    })
    const { dialog, approve, decline, decisions } = await inbox(page, [row], {
      [action === 'restore_backup' ? 'verify_backup' : 'preview_point']: {
        expected_sequence: 9,
        counts: { notes: 12 },
        items: [{ kind: 'note', id: 'memo', title: 'Saved note', revision: 2, current_revision: 3 }]
      }
    })
    await dialog.getByRole('button', { name: /Restore/ }).click()
    await expect(dialog).toContainText(action === 'restore_item' ? 'Saved note' : '12 notes')
    if (action !== 'restore_item') await expect(dialog).toContainText('pause Cloud sync')
    await expect(approve).toBeDisabled()
    await expect(decline).toBeEnabled()
    await dialog.getByRole('checkbox').check()
    await approve.click()
    await expect(dialog).toHaveCount(0)
    if (action !== 'restore_item')
      await expect(page.getByRole('dialog', { name: 'Workspace restored' })).toBeVisible()
    expect(decisions).toEqual([{ review_id: row.review_id, approve: true, preview_sequence: 9 }])
  })
}
