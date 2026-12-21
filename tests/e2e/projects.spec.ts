import { expect, test, type Page } from '@playwright/test'
import { call } from './api'
import type { ProjectData } from '../../src/project'

const button = (page: Page, name: string) => page.getByRole('button', { name, exact: true })
const view = (page: Page, name: string) =>
  page.getByRole('navigation', { name: 'Project views' }).getByRole('button', { name, exact: true })
const uid = () => crypto.randomUUID().slice(0, 8)
const read = (page: Page, project_id: string): Promise<ProjectData> =>
  call(page, 'read_project', { project_id })

test('project pins persist in the sidebar independently of map pins', async ({ page }) => {
  await page.goto('/')
  const project = 'Reading ' + uid()
  const { id: project_id } = await call(page, 'save_project', { name: project, color: '#17694b' })
  const doc = await call(page, 'create_document', { project_id, title: 'Summary ' + uid() })
  await call(page, 'save_position', { project_id, kind: 'document', id: doc.id, pinned: true })
  await button(page, 'Projects').click()
  await page.getByLabel('Find a project').fill(project)
  await button(page, 'Pin project ' + project).click()
  await expect(button(page, 'Unpin project ' + project)).toHaveAttribute('aria-pressed', 'true')
  await page.reload()
  await expect(page.locator('.project-nav .row').first()).toHaveAccessibleName(project)
  await button(page, project).click()
  await button(page, 'Unpin project ' + project).click()
  await expect(button(page, 'Pin project ' + project)).toHaveAttribute('aria-pressed', 'false')
  await expect(button(page, 'Unpin ' + doc.title)).toBeVisible()
  await expect(page.locator('.project-nav .pin')).toHaveCount(0)
})

test('create a project, write a document and reuse its live copy in a second project', async ({ page }) => {
  const project = 'Fieldwork ' + uid(),
    sheet = 'Costs ' + uid(),
    draft = 'Expedition ' + uid(),
    text = 'Working survey notes ' + uid()
  await page.goto('/')
  await button(page, 'Projects').click()
  await button(page, 'Create a new project').click()
  await page.getByLabel('Project name').fill(project)
  await button(page, 'Create project').click()
  await expect(page.getByRole('heading', { name: project })).toBeVisible()
  const firstId = new URL(page.url()).hash.split('/')[1]
  await button(page, 'New document').click()
  await page.getByLabel('Document title').fill(draft)
  await button(page, 'Create document').click()
  await page.getByRole('textbox', { name: 'Document body' }).fill(text)
  await button(page, project).click()
  await view(page, 'Workspace').click()
  await button(page, 'New sheet').click()
  await page.getByLabel('Sheet title').fill(sheet)
  await button(page, 'Create sheet').click()
  await expect(page.getByLabel('Sheet name')).toHaveValue(sheet)
  const original = await read(page, firstId)
  expect(original.items.map((i) => i.title).sort()).toEqual([draft, sheet].sort())
  await button(page, project).click()
  await button(page, 'All projects').click()
  await page.getByRole('button', { name: 'Open project Personal' }).click()
  await button(page, 'Add existing').click()
  const modal = page.getByRole('dialog', { name: 'Add existing item' })
  await modal.getByRole('searchbox').fill(draft)
  await modal.getByText(draft, { exact: true }).click()
  await expect(page.getByRole('searchbox', { name: 'Search project items' })).toBeVisible()
  const shared = (await read(page, 'personal')).items.find((i) => i.title === draft)
  expect(shared?.id).toBe(original.items.find((i) => i.title === draft)?.id)
  await page.getByText(draft, { exact: true }).click()
  await expect(page.getByRole('textbox', { name: 'Document body' })).toHaveText(text)
})

test('links and backlinks, map drag, pins, grouping and issue status survive a reload', async ({ page }) => {
  await page.goto('/')
  const { id: project_id } = await call(page, 'save_project', { name: 'Thesis ' + uid(), color: '#167768' })
  const doc = await call(page, 'create_document', { project_id, title: 'Draft ' + uid() })
  const sheet = await call(page, 'create_sheet', {
    project_id,
    title: 'Forecast ' + uid(),
    cells: { A1: { raw: '45' } }
  })
  const issue = await call(page, 'create_issue', {
    kind: 'sheet',
    file_id: sheet.id,
    file_revision: sheet.revision,
    range: 'A1',
    body: 'Verify model ' + uid()
  })
  await page.goto('/?projects#project/' + project_id)
  await view(page, 'Workspace').click()
  await button(page, 'Connections for ' + doc.title).click()
  const dialog = page.getByRole('dialog', { name: 'Item connections' })
  await button(page, 'Add connection').click()
  await dialog.getByText(sheet.title, { exact: true }).click()
  await dialog.getByLabel('Relationship').fill('Based on')
  await dialog.getByLabel('Location in target').fill('A1')
  await button(page, 'Save connection').click()
  await expect(dialog.getByText('→ Based on · A1')).toBeVisible()
  await button(page, 'Close connections').click()
  await button(page, 'Connections for ' + sheet.title).click()
  await expect(dialog.getByText('← Based on · A1')).toBeVisible()
  await button(page, 'Close connections').click()
  await view(page, 'Map').click()
  const card = button(page, 'Document · ' + doc.title)
  await expect(card).toBeVisible()
  const box = (await card.boundingBox())!
  const x = box.x + box.width / 2,
    y = box.y + box.height / 2
  await page.mouse.move(x, y)
  await page.mouse.down()
  await page.mouse.move(x + 40, y + 45, { steps: 5 })
  await page.mouse.up()
  const saved = async () => (await read(page, project_id)).items.find((i) => i.id === doc.id)!
  await expect.poll(async () => (await saved()).x).toBeDefined()
  const pos = await saved()
  await card.click()
  await button(page, 'Pin to overview').click()
  await expect(button(page, 'Unpin')).toBeVisible()
  await page.getByLabel('Map label').fill('Outline')
  await page.getByLabel('Group', { exact: true }).fill('Planning')
  await button(page, 'Save map details').click()
  await expect(button(page, 'Document · Outline')).toBeVisible()
  await button(page, '1 step').click()
  await expect(button(page, 'Issue · ' + issue.body)).toHaveCount(0)
  await button(page, '2 steps').click()
  await expect(button(page, 'Issue · ' + issue.body)).toBeVisible()
  await page.getByLabel('Map layout').selectOption('group')
  await expect(button(page, 'Document · Outline')).toBeVisible()
  await view(page, 'Issues').click()
  await page.getByLabel('Status for ' + issue.body).selectOption('resolved')
  await expect
    .poll(async () => (await call(page, 'get_issue_context', { id: issue.id })).status)
    .toBe('resolved')
  await page.reload()
  await expect(button(page, 'Unpin ' + doc.title)).toBeVisible()
  expect(await saved()).toMatchObject({
    x: pos.x,
    y: pos.y,
    group: 'Planning',
    label: 'Outline',
    pinned: true
  })
})

test('a narrow display can attach an existing sheet to a deadline without duplicating it', async ({
  page
}) => {
  await page.setViewportSize({ width: 390, height: 844 })
  await page.goto('/')
  const project = 'Lab ' + uid()
  const { id: project_id } = await call(page, 'save_project', { name: project, color: '#975930' })
  const deadline = await call(page, 'create_deadline', {
    project,
    title: 'Report ' + uid(),
    due_local: '2029-07-14',
    reminders: []
  })
  const sheet = await call(page, 'create_sheet', { project_id, title: 'Readings ' + uid(), cells: {} })
  await page.goto('/?compact#project/' + project_id)
  await view(page, 'Workspace').click()
  await button(page, 'Connections for ' + sheet.title).click()
  const dialog = page.getByRole('dialog', { name: 'Item connections' })
  await button(page, 'Attach to deadline').click()
  await dialog.getByRole('searchbox').fill(deadline.title)
  await dialog.getByText(deadline.title, { exact: true }).click()
  await button(page, 'Attach').click()
  await expect(dialog.getByText('→ Attached to')).toBeVisible()
  await button(page, 'Close connections').click()
  const data = await read(page, project_id)
  expect(data.links).toContainEqual(
    expect.objectContaining({
      from_kind: 'sheet',
      from_id: sheet.id,
      to_kind: 'deadline',
      to_id: deadline.id,
      label: 'Attached to',
      manual: true
    })
  )
  expect(data.items.filter((i) => i.kind === 'sheet')).toHaveLength(1)
  await view(page, 'Map').click()
  await expect(page.getByRole('region', { name: 'Project map' })).toBeVisible()
  expect(await page.locator('.pane').evaluate((e) => e.scrollWidth - e.clientWidth)).toBe(0)
})

test('adding a deadline keeps the draft, its notes and its original identity', async ({ page }) => {
  await page.goto('/')
  const { id: project_id } = await call(page, 'save_project', { name: 'Seminar ' + uid(), color: '#005566' })
  const doc = await call(page, 'create_document', {
    project_id,
    title: 'Seminar draft ' + uid(),
    word_target: 750
  })
  const note = await call(page, 'save_research_note', {
    document_id: doc.id,
    title: 'First source',
    body: 'Field measurements.'
  })
  await page.goto('/?schedule#document/' + doc.id)
  const body = page.getByRole('textbox', { name: 'Document body' })
  await body.fill('Keep my original work')
  await button(page, 'Edit document · ' + doc.title).click()
  await button(page, 'Add deadline to this document').click()
  const modal = page.getByRole('dialog')
  await expect(modal.getByLabel('Deadline title')).toHaveValue(doc.title)
  await modal.getByLabel('Due date').fill('2099-12-10')
  await button(page, 'Create deadline').click()
  await expect(modal).toHaveCount(0)
  await expect(page).toHaveURL(new RegExp('#deadline/' + doc.id + '$'))
  await page.reload()
  await expect(body).toHaveText('Keep my original work')
  const project = await read(page, project_id)
  expect(project.items.filter((i) => i.kind === 'document')).toHaveLength(1)
  expect(project.items.find((i) => i.kind === 'note' && i.id === note.id)?.deadline_id).toBe(doc.id)
})
