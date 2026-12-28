import { expect, test } from '@playwright/test'
import { call } from './api'
import type { ProjectData } from '../../src/project'

test('Personal map displays 677 grouped entities and every link as batches arrive', async ({ page }) => {
  test.setTimeout(120_000)
  const project_id = 'personal'
  const prefix = 'Finance ' + crypto.randomUUID().slice(0, 8)
  const read = (): Promise<ProjectData> => call(page, 'read_project', { project_id })
  // Use the real local API and avoid opening hundreds of create dialogs.
  await page.goto('/appearance.js')
  const ids: string[] = []
  for (let first = 0; first < 677; first += 12) {
    const batch = Array.from({ length: Math.min(12, 677 - first) }, (_, n) =>
      call(page, 'create_entity', { name: prefix + ' Topic ' + (first + n), kind: 'topic' })
    )
    ids.push(...(await Promise.all(batch)).map((row) => row.id))
  }
  expect(new Set(ids).size).toBe(677)
  const items = ids.map((id, i) => ({
    kind: 'entity',
    id,
    group: 'Division ' + (i % 6),
    pinned: i < 6
  }))
  const links = ids.slice(6).map((id, i) => ({
    from_kind: 'entity',
    from_id: ids[i % 6],
    to_kind: 'entity',
    to_id: id,
    label: 'Includes'
  }))
  await page.goto('/?bulk#project/personal')
  await page
    .getByRole('navigation', { name: 'Project views' })
    .getByRole('button', { name: 'Map', exact: true })
    .click()
  const query = page.getByRole('searchbox', { name: 'Search map' })
  await query.fill(prefix)
  for (let first = 0; first < items.length; first += 100) {
    const batch = items.slice(first, first + 100)
    expect((await call(page, 'bulk_add_project_items', { project_id, items: batch })).count).toBe(
      batch.length
    )
  }
  for (let first = 0; first < links.length; first += 100) {
    const batch = links.slice(first, first + 100)
    expect((await call(page, 'bulk_link_items', { links: batch })).count).toBe(batch.length)
  }
  const map = page.getByRole('region', { name: 'Map view' })
  await expect(map.locator('.totals')).toHaveText('677 items · 671 connections')
  await map.getByLabel('Map layout').selectOption('group')
  await expect(page.getByRole('region', { name: 'Project map' })).toHaveAttribute('aria-busy', 'false')
  const data = await read()
  const members = new Set(ids)
  const endpoints = data.links.filter((e) => members.has(e.from_id) || members.has(e.to_id))
  expect(endpoints).toHaveLength(671)
  const expected = new Set(links.map((e) => e.from_id + ':' + e.to_id))
  for (const e of endpoints) {
    expect(e.manual && e.label === 'Includes' && expected.delete(e.from_id + ':' + e.to_id)).toBeTruthy()
  }
  expect(expected.size).toBe(0)
  expect(
    new Map(data.items.filter((item) => members.has(item.id)).map((item) => [item.id, item.group]))
  ).toEqual(new Map(items.map((item) => [item.id, item.group])))
  await query.fill(prefix + ' Topic 676')
  const last = page.getByRole('button', { name: 'Entity · ' + prefix + ' Topic 676', exact: true })
  await last.click()
  await expect(map.getByLabel('Group', { exact: true })).toHaveValue('Division 4')
  await expect(map.getByTitle('Show ' + prefix + ' Topic 4 on map')).toBeVisible()
  await call(page, 'bulk_add_project_items', {
    project_id,
    items: [{ ...items[676], group: 'Updated group' }]
  })
  await expect(map.getByLabel('Group', { exact: true })).toHaveValue('Updated group')
})
