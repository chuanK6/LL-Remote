import actions from './shortcut-actions.json' with { type: 'json' }

export interface Shortcut { ctrl: boolean; alt: boolean; shift: boolean; key: string }
export type ShortcutAction = keyof typeof actions
export type Shortcuts = Record<'mouse' | 'disconnect' | 'display', Shortcut> & Partial<Record<ShortcutAction, Shortcut>>

export const shortcutItems = actions
export const shortcutActions = Object.keys(actions) as ShortcutAction[]
export const defaultShortcuts = (): Shortcuts => ({
  mouse: { ctrl: true, alt: true, shift: true, key: 'Z' },
  disconnect: { ctrl: true, alt: true, shift: true, key: 'D' },
  display: { ctrl: true, alt: true, shift: true, key: 'L' },
})

export function readShortcut(event: KeyboardEvent): Shortcut | null {
  const key = /^Digit[0-9]$/.test(event.code) ? event.code.slice(-1) : event.key.toUpperCase()
  if (event.metaKey || event.isComposing || event.getModifierState('AltGraph') ||
    !(/^(?:[A-Z0-9])$/.test(key) && (event.ctrlKey || event.altKey || event.shiftKey) || /^F(?:[1-9]|1[0-2])$/.test(key))) return null
  return { ctrl: event.ctrlKey, alt: event.altKey, shift: event.shiftKey, key }
}

export function formatShortcut(shortcut: Shortcut): string {
  return [shortcut.ctrl && 'Ctrl', shortcut.alt && 'Alt', shortcut.shift && 'Shift', shortcut.key].filter(Boolean).join(' + ')
}

export function boundAction(bindings: Shortcuts, shortcut: Shortcut, except?: ShortcutAction) {
  return shortcutActions.find(action => {
    const binding = bindings[action]
    return action !== except && binding && binding.key === shortcut.key && binding.ctrl === shortcut.ctrl
      && binding.alt === shortcut.alt && binding.shift === shortcut.shift
  })
}

export function shortcutConflict(bindings: Shortcuts, action: ShortcutAction, shortcut: Shortcut) {
  if (shortcut.key === 'F12' && shortcut.ctrl && shortcut.alt && shortcut.shift) return '此组合用于紧急解除隐私屏，请换一个按键。'
  if (shortcut.key === 'F4' && shortcut.alt && !shortcut.ctrl && !shortcut.shift) return 'Alt + F4 用于关闭窗口，请换一个按键。'
  const conflict = boundAction(bindings, shortcut, action)
  return conflict ? '此组合已用于「' + actions[conflict].label + '」，请换一个按键。' : ''
}

export function eventAction(event: KeyboardEvent, bindings: Shortcuts) {
  if (event.defaultPrevented || (event.target instanceof HTMLElement &&
    event.target.closest('input, textarea, select, [contenteditable], dialog[open]'))) return
  const shortcut = readShortcut(event)
  if (!shortcut) return
  const action = boundAction(bindings, shortcut)
  if (action) event.preventDefault()
  if (!event.repeat) return action
}
