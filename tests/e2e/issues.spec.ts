import { expect, test, type Page } from '@playwright/test'
import { call } from './api'

const button = (page: Page, name: string) => page.getByRole('button', { name, exact: true })
const documentBody = (page: Page) => page.getByRole('textbox', { name: 'Document body' })
async function seed(page: Page) {
  await page.goto('/')
  const id = crypto.randomUUID().slice(0, 8)
  const deadline = await call(page, 'create_deadline', { title: 'Methods ' + id, due_local: '2029-06-10' })
  const sheet = await call(page, 'create_sheet', {
    title: 'Survey ' + id,
    deadline_id: deadline.id,
    cells: { A1: { raw: 'Count' }, A2: { raw: '3' }, B2: { raw: '=A2*2' } }
  })
  return { deadline, sheet }
}
async function selectWord(page: Page) {
  await page.keyboard.press('End')
  await page.keyboard.down('Shift')
  for (let i = 0; i < 5; i++) await page.keyboard.press('ArrowLeft')
  await page.keyboard.up('Shift')
}

test('highlights a precise selection, preserves context, focuses ChatGPT and tracks the thread independently of document revisions', async ({
  page
}) => {
  const { deadline, sheet } = await seed(page)
  await page.goto('/?issue#deadline/' + deadline.id)
  const body = documentBody(page)
  await body.fill('Review the total')
  await selectWord(page)
  await page.keyboard.press('Control+Alt+m')
  const sidebar = page.getByRole('complementary', { name: 'Issues' })
  await expect(sidebar).toContainText('“total”')
  await page.getByLabel('Issue description').fill('Check survey totals')
  await button(page, 'Add context').click()
  const picker = page.getByRole('dialog', { name: 'Add supporting link' })
  await picker.getByRole('searchbox').fill(sheet.title)
  await picker.getByRole('button', { name: new RegExp(sheet.title) }).click()
  await picker.getByLabel('Cell or range').fill('A1:B2')
  await button(page, 'Add link').click()
  await button(page, 'Create issue').click()
  await expect(body.locator('[data-issue]')).toHaveText('total')
  const issues = await call(page, 'list_issues', { file_id: deadline.id })
  expect(issues[0].segments[0]).toMatchObject({ quote: 'total', start: 11, end: 16 })
  expect(issues[0].links[0]).toMatchObject({ kind: 'sheet', id: sheet.id, locator: 'A1:B2' })
  await button(page, 'Focus for ChatGPT').click()
  await expect.poll(async () => (await call(page, 'get_context', {})).focus?.id).toBe(issues[0].id)
  await page.getByRole('textbox', { name: 'Reply' }).fill('Confirmed against the sheet')
  await button(page, 'Reply').click()
  await expect(sidebar).toContainText('Confirmed against the sheet')
  await page.getByLabel('Issue status').selectOption('in_review')
  await expect
    .poll(async () => (await call(page, 'get_issue_context', { id: issues[0].id })).status)
    .toBe('in_review')
  expect((await call(page, 'read_document', { document_id: deadline.id })).revision).toBe(
    issues[0].file_revision
  )
  await button(page, 'Close issues').click()
  await page.reload()
  await body.locator('[data-issue]').click()
  await expect(sidebar).toContainText('Confirmed against the sheet')
  await button(page, 'Resolve').click()
  await expect(button(page, 'Reopen')).toBeVisible()
  await button(page, 'Close issues').click()
  await expect(body.locator('[data-issue]')).toHaveCount(0)
})

test('annotates a sheet range, shows changed data and reattaches the thread', async ({ page }) => {
  const { sheet } = await seed(page)
  await page.goto('/?issue#sheet/' + sheet.id)
  const address = page.getByLabel('Cell address')
  await address.fill('A1:B2')
  await address.press('Enter')
  await button(page, 'Add issue').click()
  await page.getByLabel('Issue description').fill('Verify this formula')
  await button(page, 'Create issue').click()
  await expect(button(page, 'Open issue at B2')).toBeVisible()
  await button(page, 'Close issues').click()
  await page.locator('[data-cell="A2"]').click()
  await page.getByLabel('Formula bar').fill('8')
  await page.getByLabel('Formula bar').press('Enter')
  await expect(page.locator('.status')).toHaveText('Saved locally')
  await button(page, 'Open issue at B2').click()
  await expect(page.getByText(/The original selection changed/)).toBeVisible()
  await button(page, 'Reattach').click()
  await address.fill('B2')
  await address.press('Enter')
  await button(page, 'Attach selection').click()
  await expect.poll(async () => (await call(page, 'list_issues', { file_id: sheet.id }))[0].range).toBe('B2')
  await expect(button(page, 'Open issue at A1')).toHaveCount(0)
  await expect(button(page, 'Open issue at B2')).toBeVisible()
})

test('links a sheet range through double brackets and follows it after reload', async ({ page }) => {
  const { deadline, sheet } = await seed(page)
  await page.goto('/?issue#deadline/' + deadline.id)
  await documentBody(page).click()
  await page.keyboard.type('[[')
  const dialog = page.getByRole('dialog', { name: 'Insert workspace link' })
  await dialog.getByRole('searchbox').fill(sheet.title)
  await dialog.getByRole('button', { name: new RegExp(sheet.title) }).click()
  await dialog.getByLabel('Cell or range').fill('A1:B2')
  await button(page, 'Add link').click()
  await expect(documentBody(page).getByRole('link')).toContainText(sheet.title)
  await expect(page.locator('.save-state')).toContainText('Saved')
  const refs = await call(page, 'get_connections', { kind: 'sheet', id: sheet.id })
  expect(refs.links.some((l: { locator?: string }) => l.locator === 'A1:B2')).toBe(true)
  await page.reload()
  await documentBody(page).getByRole('link').click()
  await expect(page.getByLabel('Cell address')).toHaveValue('A1:B2')
})

test('standalone documents keep notes, open linked issues directly and apply only a reviewed selection', async ({
  page
}) => {
  await page.goto('/')
  const title = 'Policy ' + crypto.randomUUID().slice(0, 8)
  const { id } = await call(page, 'create_document', { title, project_id: 'personal' })
  await page.goto('/?issue#document/' + id)
  await expect(page.getByRole('heading', { name: title })).toBeVisible()
  await expect(page.getByText('Invalid Date')).toHaveCount(0)
  const body = documentBody(page)
  await body.fill('Review the total')
  await button(page, 'New note').click()
  const dialog = page.getByRole('dialog')
  await dialog.getByLabel('Title', { exact: true }).fill('Workbook check')
  await dialog.getByLabel('Exact quotation').fill('The current value is six.')
  await button(page, 'Save note').click()
  await expect(page.getByText('Workbook check')).toBeVisible()
  const [note] = await call(page, 'list_notes', { document_id: id })
  expect(note.document_id).toBe(id)
  expect(note.deadline_id).toBeNull()
  // Notes and the draft save independently. Read the committed block revision
  // before asking the server to validate the exact selection.
  await expect(page.locator('.save-state')).toContainText('Saved locally')
  const file = await call(page, 'read_document', { document_id: id })
  const block_id = file.content.content[0].attrs.id
  const issue = await call(page, 'create_issue', {
    kind: 'document',
    file_id: id,
    file_revision: file.revision,
    body: 'Check amount',
    segments: [{ block_id, start: 11, end: 16, quote: 'total' }]
  })
  await call(page, 'propose_document_edit', {
    document_id: id,
    revision: file.revision,
    mode: 'replace_selection',
    block_id,
    from: 11,
    to: 16,
    original: 'total',
    text: 'amount',
    issue_id: issue.id,
    reason: 'More precise term'
  })
  await page.goto('/?thread#issue/' + issue.id)
  await expect(page.getByRole('complementary', { name: 'Issues' })).toContainText('Check amount')
  await expect(body.locator('[data-issue]')).toHaveText('total')
  await button(page, 'Suggested edits').click()
  await expect(body).toHaveText('Review the total')
  await button(page, 'Replace selection').click()
  await button(page, 'Accept').click()
  await expect(body).toHaveText('Review the amount')
  await button(page, 'Issues').click()
  await expect(page.getByText(/The original selection changed/)).toBeVisible()
  await expect(body.locator('[data-issue]')).toHaveCount(0)
  const saved = await call(page, 'get_issue_context', { id: issue.id })
  expect(saved.status).toBe('open')
  expect(saved.original.segments[0].quote).toBe('total')
})

test('adds an issue to a pinned figure while preserving its source metadata', async ({ page }) => {
  const { deadline, sheet } = await seed(page)
  await page.goto('/?figure-issue#deadline/' + deadline.id)
  await button(page, 'Insert').click()
  await page.getByLabel('Cell range').fill('A1:B2')
  await button(page, 'Insert figure').click()
  await expect(page.getByRole('figure', { name: sheet.title })).toBeVisible()
  await button(page, 'Add issue').click()
  await page.getByLabel('Issue description').fill('Confirm data source')
  await button(page, 'Create issue').click()
  await expect(page.locator('.figure-block[data-issue]')).toHaveCount(1)
  const [issue] = await call(page, 'list_issues', { file_id: deadline.id })
  const thread = await call(page, 'get_issue_context', { id: issue.id })
  expect(thread.original.blocks[0].figure.sheet_id).toBe(sheet.id)
  expect(thread.original.blocks[0].figure.range).toBe('A1:B2')
})
