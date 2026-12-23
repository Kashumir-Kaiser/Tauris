import { categories, entityToken, mentionQuery, searchEntities, type Entity } from './model'
import { entityVersion } from './changes'
import './mentions.css'

// A shared keyboard menu for both native fields and the rich text editor.
// Keep the real editor focused so a click never moves the insertion point.
export function createSuggestions(
  node: HTMLElement,
  accept: (token: string, entity: Entity) => void,
  position: () => Pick<DOMRect, 'left' | 'bottom' | 'top'>
) {
  const menu = document.createElement('div')
  menu.className = 'entity-suggestions'
  menu.setAttribute('role', 'listbox')
  menu.setAttribute('aria-label', 'Entity suggestions')
  menu.id = 'entities-' + crypto.randomUUID()
  let pending = 0,
    query = '',
    generation = 0,
    index = 0,
    options: Entity[] = []
  function hide() {
    ++generation
    clearTimeout(pending)
    query = ''
    options = []
    if (!menu.isConnected) return
    menu.remove()
    node.removeAttribute('aria-activedescendant')
    node.removeAttribute('aria-controls')
    window.removeEventListener('resize', place)
    window.removeEventListener('scroll', place, true)
  }
  function place() {
    if (!node.isConnected || !menu.isConnected) return
    const { left, top, bottom } = position()
    const height = menu.offsetHeight
    menu.style.left = Math.max(6, Math.min(left, window.innerWidth - menu.offsetWidth - 6)) + 'px'
    const above = bottom + height > window.innerHeight - 8 && top > height + 8
    menu.style.top =
      Math.max(6, Math.min(above ? top - height - 5 : bottom + 5, window.innerHeight - height - 6)) + 'px'
  }
  function highlight(i: number) {
    index = (i + options.length) % options.length
    for (let j = 0; j < menu.children.length; ++j)
      menu.children[j].setAttribute('aria-selected', String(j === index))
    const current = menu.children[index]
    node.setAttribute('aria-activedescendant', current.id)
    current.scrollIntoView({ block: 'nearest' })
  }
  function choose(i: number) {
    const item = options[i]
    hide()
    if (item) accept(entityToken(item), item)
  }
  function show(input: string) {
    if (query === input) {
      place()
      return
    }
    hide()
    if (!input) return
    query = input
    const request = generation
    pending = window.setTimeout(async () => {
      try {
        const hits = await searchEntities(input, 7)
        if (request !== generation || !hits.length || !node.isConnected || !node.matches(':focus-within'))
          return
        options = hits
        menu.replaceChildren()
        options.forEach((entity, i) => {
          const button = document.createElement('button')
          button.type = 'button'
          button.tabIndex = -1
          button.id = menu.id + '-' + i
          button.setAttribute('role', 'option')
          const token = document.createElement('strong'),
            name = document.createElement('span')
          token.textContent = entityToken(entity)
          name.textContent = entity.symbol ? entity.name : categories[entity.kind]
          button.append(token, name)
          button.onpointerdown = (e) => e.preventDefault()
          button.onclick = () => choose(i)
          menu.append(button)
        })
        node.setAttribute('aria-controls', menu.id)
        ;(node.closest('dialog') || document.body).append(menu)
        place()
        highlight(0)
        window.addEventListener('resize', place)
        window.addEventListener('scroll', place, true)
      } catch {
        if (request === generation) hide()
      }
    }, 95)
  }
  function keydown(e: KeyboardEvent) {
    if (!options.length || e.isComposing || e.altKey || e.ctrlKey || e.metaKey || e.shiftKey) return false
    if (!['Enter', 'ArrowDown', 'ArrowUp', 'Escape', 'Tab'].includes(e.key)) return false
    e.preventDefault()
    e.stopPropagation()
    if (e.key === 'Escape') hide()
    else if (e.key === 'Enter' || e.key === 'Tab') choose(index)
    else highlight(index + (e.key === 'ArrowUp' ? -1 : 1))
    return true
  }
  const stop = entityVersion.subscribe(() => {
    if (query) {
      const previous = query
      hide()
      show(previous)
    }
  })
  node.addEventListener('blur', hide)
  return {
    show,
    hide,
    keydown,
    destroy() {
      stop()
      hide()
      node.removeEventListener('blur', hide)
    }
  }
}

export function mentions(node: HTMLInputElement | HTMLTextAreaElement) {
  const current = () =>
    node.selectionStart === node.selectionEnd
      ? mentionQuery(node.value.slice(0, node.selectionStart ?? 0))
      : null
  let inserting = false
  const menu = createSuggestions(
    node,
    (token) => {
      const match = current()
      if (!match || node.selectionStart == null) return
      const end = node.selectionStart
      const suffix = end === node.value.length || !/[\s.,:;!?)]/.test(node.value[end]) ? ' ' : ''
      node.setRangeText(token + suffix, match.start, end, 'end')
      inserting = true
      node.dispatchEvent(new Event('input', { bubbles: true }))
      inserting = false
    },
    () => node.getBoundingClientRect()
  )
  function refresh() {
    if (inserting) return
    const match = current()
    if (match) menu.show(match.query)
    else menu.hide()
  }
  function key(e: KeyboardEvent) {
    if (!menu.keydown(e) && ['ArrowLeft', 'ArrowRight', 'End', 'Home'].includes(e.key)) menu.hide()
  }
  node.addEventListener('input', refresh)
  node.addEventListener('click', menu.hide)
  node.addEventListener('keydown', key as EventListener)
  return {
    destroy() {
      menu.destroy()
      node.removeEventListener('input', refresh)
      node.removeEventListener('click', menu.hide)
      node.removeEventListener('keydown', key as EventListener)
    }
  }
}
