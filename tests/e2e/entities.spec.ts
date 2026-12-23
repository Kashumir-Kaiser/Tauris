import { expect, test, type Page } from '@playwright/test'
import { call } from './api'

const button = (page: Page, name: string) => page.getByRole('button', { name, exact: true })
const code = () => 'T' + crypto.randomUUID().slice(0, 7).toUpperCase()

test('create and find a financial entity, complete a mention and filter related deadlines', async ({
  page
}) => {
  const symbol = code(),
    name = 'Equity ' + symbol,
    alias = 'Alias' + symbol
  await page.goto('/')
  await button(page, 'Entities').click()
  await button(page, 'New entity').click()
  const dialog = page.getByRole('dialog', { name: 'New entity' })
  await dialog.getByLabel('Entity name').fill(name)
  await dialog.getByLabel('Symbol').fill(symbol)
  await dialog.getByLabel('Exchange').fill('NASDAQ')
  await dialog.getByLabel('Aliases').fill(alias)
  await dialog.getByLabel('Project').selectOption('personal')
  await button(page, 'Create entity').click()
  await expect(page.getByRole('heading', { name })).toBeVisible()
  await expect(page).toHaveURL(/#entity\//)
  await page.getByTitle('New deadline (N)').click()
  const title = page.getByLabel('Deadline title')
  await title.fill('Review $' + symbol.slice(0, -1))
  await expect(page.getByRole('option', { name: new RegExp(symbol) })).toBeVisible()
  await title.press('Enter')
  const expected = 'Review $NASDAQ:' + symbol
  await expect(title).toHaveValue(expected + ' ')
  await page.getByLabel('Due date').fill('2099-02-24')
  await button(page, 'Create deadline').click()
  await expect(page.getByRole('dialog')).toHaveCount(0)
  await page.keyboard.press('Control+k')
  const search = page.getByRole('dialog', { name: 'Search workspace' })
  await search.getByRole('searchbox').fill(alias)
  await search.getByText(name, { exact: true }).click()
  const activity = page.getByRole('region', { name: 'Research activity' })
  await activity.getByLabel('Item type').selectOption('deadline')
  await activity.getByLabel('Status').selectOption('completed')
  await expect(activity.getByText('No activity matches these filters.')).toBeVisible()
  await activity.getByLabel('Status').selectOption('open')
  await expect(activity.locator('strong').filter({ hasText: expected })).toBeVisible()
  await expect(page.getByRole('complementary').getByText(expected, { exact: true })).toBeVisible()
  await button(page, 'All entities').click()
  await page.getByLabel('Search entities').fill(alias)
  await button(page, 'Open entity ' + name).click()
  await button(page, 'Edit entity').click()
  await page.getByLabel('Entity name').fill(name + ' revised')
  await button(page, 'Save changes').click()
  await expect(page.getByRole('heading', { name: name + ' revised' })).toBeVisible()
})

test('manual tags connect a sheet to an entity, with optional project map visibility', async ({ page }) => {
  await page.goto('/')
  const symbol = code(),
    name = 'Industry ' + symbol
  const { id: project_id } = await call(page, 'save_project', { name: 'Markets ' + symbol, color: '#17694b' })
  const { id } = await call(page, 'create_entity', { kind: 'sector', name, project_id })
  const sheet = await call(page, 'create_sheet', { title: 'Forecast ' + symbol, project_id, cells: {} })
  await page.goto('/?entities#entity/' + id)
  await button(page, 'Tag item').click()
  const picker = page.getByRole('dialog', { name: 'Tag item' })
  await picker.getByRole('searchbox').fill(sheet.title)
  await picker.getByText(sheet.title, { exact: true }).click()
  await expect(page.getByText(sheet.title, { exact: true })).toBeVisible()
  await page.setViewportSize({ width: 390, height: 844 })
  expect(await page.locator('.pane').evaluate((e) => e.scrollWidth - e.clientWidth)).toBe(0)
  await page.setViewportSize({ width: 1280, height: 800 })
  await page.goto('/?entitymap#project/' + project_id)
  await page
    .getByRole('navigation', { name: 'Project views' })
    .getByRole('button', { name: 'Map', exact: true })
    .click()
  const card = button(page, 'Entity · ' + name)
  await expect(card).toBeVisible()
  await button(page, 'Map filters').click()
  await page.getByLabel('Show entities').uncheck()
  await button(page, 'Done').click()
  await expect(card).toHaveCount(0)
  await expect(button(page, 'Sheet · ' + sheet.title)).toBeVisible()
  await button(page, 'Map filters').click()
  await button(page, 'Clear filters').click()
  await button(page, 'Done').click()
  await expect(card).toBeVisible()
})

test('delete from a row or detail, undo and restore all connections from Trash', async ({ page }) => {
  await page.goto('/')
  const name = 'Counterparty ' + code()
  const { id } = await call(page, 'create_entity', { kind: 'counterparty', name, project_id: 'personal' })
  const sheet = await call(page, 'create_sheet', {
    title: 'Estimates ' + code(),
    project_id: 'personal',
    cells: {}
  })
  const item = { id: sheet.id, kind: 'sheet' }
  await call(page, 'tag_entity', { ...item, entity_id: id })
  await button(page, 'Entities').click()
  await page.getByLabel('Search entities').fill(name)
  const actions = button(page, 'Actions for ' + name)
  await actions.press('ArrowUp')
  await expect(button(page, 'Delete entity')).toBeFocused()
  await page.keyboard.press('Enter')
  const dialog = page.getByRole('dialog', { name: 'Delete entity?' })
  await expect(dialog).toContainText(name)
  await expect(dialog).toContainText('1 linked item · 1 project')
  await page.keyboard.press('Escape')
  await expect(actions).toBeFocused()
  await actions.click()
  await button(page, 'Delete entity').click()
  await button(page, 'Move to Trash').click()
  await expect(actions).toHaveCount(0)
  await expect(page.getByText('No matching entities')).toBeVisible()
  expect(await call(page, 'list_entity_tags', item)).toEqual([])
  await button(page, 'Undo').click()
  await button(page, 'Open entity ' + name).click()
  await expect(page.getByText(sheet.title, { exact: true })).toBeVisible()

  await page.getByLabel('Item type').selectOption('note')
  await expect(page.getByText('No activity matches these filters.')).toBeVisible()
  await button(page, 'Delete entity').click()
  await expect(dialog).toContainText('1 linked item · 1 project')
  await button(page, 'Move to Trash').click()
  await expect(page.getByLabel('Search entities')).toBeVisible()
  await button(page, 'Archive').click()
  await button(page, 'Trash').click()
  await page.getByLabel('Filter trash').fill(name)
  const restore = button(page, 'Restore ' + name)
  await expect(restore).toBeVisible()
  await page.setViewportSize({ width: 390, height: 844 })
  expect(await page.locator('.pane').evaluate((e) => e.scrollWidth - e.clientWidth)).toBe(0)
  await restore.click()
  await expect(restore).toHaveCount(0)
  expect(await call(page, 'list_entity_tags', item)).toMatchObject([{ id, manual: true }])
})

test('a deleted automatic ticker becomes plain text in an open draft without creating a revision', async ({
  page,
  context
}) => {
  await page.goto('/')
  const symbol = 'AUTO' + code()
  const marker = '$' + symbol
  const note = await call(page, 'save_research_note', {
    project_id: 'personal',
    title: 'Readout ' + code(),
    body: 'Earnings for ' + marker
  })
  const [entity] = await call(page, 'search_entities', { query: symbol })
  expect(entity.inferred).toBe(true)
  const draft = await call(page, 'create_document', { title: 'Outlook ' + code() })
  const document_id = draft.id
  await call(page, 'save_document', {
    document_id,
    revision: draft.revision,
    content: {
      type: 'doc',
      content: [
        {
          type: 'paragraph',
          attrs: { id: crypto.randomUUID() },
          content: [
            { type: 'text', text: 'See ' },
            { type: 'internalLink', attrs: { kind: 'entity', id: entity.id, label: marker } },
            { type: 'text', text: ' and ' },
            { type: 'internalLink', attrs: { kind: 'entity', id: entity.id, label: 'company guidance' } }
          ]
        }
      ]
    }
  })
  const original = await call(page, 'read_document', { document_id })
  await page.goto('/?draft#document/' + document_id)
  const body = page.getByRole('textbox', { name: 'Document body' })
  const links = body.getByRole('link')
  await expect(links).toHaveCount(2)
  const other = await context.newPage()
  await other.goto('/?manage#entity/' + entity.id)
  await button(other, 'Delete entity').click()
  await button(other, 'Move to Trash').click()
  await expect(links).toHaveCount(0)
  await expect(body.locator('[data-target]')).toHaveCount(0)
  await expect(body).toHaveText('See ' + marker + ' and company guidance')
  await button(other, 'Undo').click()
  await expect(links).toHaveCount(2)
  await button(other, 'Open entity ' + symbol).click()
  await button(other, 'Delete entity').click()
  await button(other, 'Move to Trash').click()
  await expect(links).toHaveCount(0)
  await button(other, 'Archive').click()
  await button(other, 'Trash').click()
  const remove = button(other, 'Delete forever · ' + symbol)
  await remove.click()
  const confirmation = other.getByRole('dialog', { name: 'Delete entity forever?' })
  await expect(confirmation).toContainText(marker)
  await button(other, 'Cancel').click()
  await remove.click()
  await button(other, 'Delete forever').click()
  await expect(remove).toHaveCount(0)
  await expect(button(other, 'Undo')).toHaveCount(0)
  await page.reload()
  await expect(body).toHaveText('See ' + marker + ' and company guidance')
  await expect(links).toHaveCount(0)
  expect(await call(page, 'read_document', { document_id })).toMatchObject({
    revision: original.revision,
    content: original.content
  })
  await call(page, 'save_research_note', { ...note, body: note.body + ' updated' })
  expect(await call(page, 'search_entities', { query: symbol })).toEqual([])
  await body.click()
  await page.keyboard.press('Control+End')
  await page.keyboard.insertText(' revised')
  await page.keyboard.press('Control+s')
  await expect(page.locator('.save-state')).toContainText('Saved')
  await page.reload()
  await expect(body).toContainText('company guidance revised')
  await expect(links).toHaveCount(0)
})

test('a concurrent rename prevents deleting the old revision', async ({ page }) => {
  await page.goto('/')
  const entity = await call(page, 'create_entity', { kind: 'topic', name: 'Macro ' + code() })
  await page.goto('/?review#entity/' + entity.id)
  await button(page, 'Delete entity').click()
  await expect(button(page, 'Move to Trash')).toBeEnabled()
  await call(page, 'update_entity', { ...entity, name: entity.name + ' changed' })
  await button(page, 'Move to Trash').click()
  await expect(page.getByRole('dialog').getByRole('alert')).toContainText('Entity changed')
  await button(page, 'Cancel').click()
  await expect(page.getByRole('heading', { name: entity.name + ' changed' })).toBeVisible()
})

test('note text, tags and autocomplete refresh while open in another window', async ({ page }) => {
  await page.goto('/')
  const name = 'Indicator' + code()
  const entity = await call(page, 'create_entity', { kind: 'macro_indicator', name })
  const token = '@{' + name + '}'
  const note = await call(page, 'save_research_note', {
    project_id: 'personal',
    title: 'Minutes ' + code(),
    body: 'Watch ' + token
  })
  await button(page, 'Research').click()
  await page.getByText(note.title, { exact: true }).first().click()
  const dialog = page.getByRole('dialog', { name: 'Research note' })
  const links = dialog.getByRole('button', { name: token, exact: true })
  await expect(links).toHaveCount(2)
  const deleted = await call(page, 'trash_entity', { id: entity.id, revision: entity.revision })
  await expect(links).toHaveCount(0)
  await expect(dialog).toContainText(note.body)
  const restored = await call(page, 'restore_entity', deleted)
  await expect(links).toHaveCount(2)
  await button(page, 'Close note').click()
  await page.getByTitle('New deadline (N)').click()
  const field = page.getByLabel('Deadline title')
  await field.fill('Review @' + name)
  const suggestion = page.getByRole('option', { name: new RegExp(name) })
  await expect(suggestion).toBeVisible()
  const trash = await call(page, 'trash_entity', restored)
  await expect(suggestion).toHaveCount(0)
  await expect(field).toHaveValue('Review @' + name)
  await call(page, 'restore_entity', trash)
  await expect(suggestion).toBeVisible()
})
