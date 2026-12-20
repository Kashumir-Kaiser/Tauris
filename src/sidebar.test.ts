import { expect, it } from 'vitest'
import { shortcuts } from './sidebar'

it('prioritizes pins and recent projects without duplicating shortcuts or retaining missing projects', () => {
  const projects = ['Alpha', 'Beta', 'Charlie', 'Delta'].map((id) => ({ id, name: id, color: '#164831' }))
  expect(
    shortcuts(projects, ['Charlie', 'missing', 'Beta'], ['Delta', 'Charlie', 'Delta', 'old']).map((p) => p.id)
  ).toEqual(['Charlie', 'Beta', 'Delta', 'Alpha'])
  expect(shortcuts([], ['Alpha'], ['Beta'])).toEqual([])
})
