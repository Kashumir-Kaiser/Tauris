import type { Editor } from '@tiptap/core'
import { createSuggestions } from '../entities/mentions'
import { mentionQuery } from '../entities/model'

export function entitySuggestions(editor: Editor) {
  const popup = createSuggestions(
    editor.view.dom,
    (label, entity) => {
      const cursor = editor.state.selection.from
      const match = current()
      if (!match) return
      editor
        .chain()
        .focus()
        .insertContentAt(
          { from: cursor - match.query.length, to: cursor },
          {
            type: 'internalLink',
            attrs: { kind: 'entity', id: entity.id, label }
          }
        )
        .run()
    },
    () => editor.view.coordsAtPos(editor.state.selection.from)
  )
  function current() {
    const { empty, $from } = editor.state.selection
    if (!empty || $from.parent.type.spec.code) return
    return mentionQuery(
      $from.parent.textBetween(Math.max(0, $from.parentOffset - 70), $from.parentOffset, '\n', '\ufffc')
    )
  }
  function update() {
    const match = current()
    if (match) popup.show(match.query)
    else popup.hide()
  }
  editor.on('selectionUpdate', update)
  editor.on('update', update)
  editor.on('blur', popup.hide)
  editor.on('destroy', popup.destroy)
  return popup
}
