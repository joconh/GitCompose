import { nextTick, onUnmounted, watch, type Ref } from 'vue'

const FOCUSABLE = 'a[href], button:not([disabled]), input:not([disabled]), select:not([disabled]), textarea:not([disabled]), [tabindex]:not([tabindex="-1"])'

/**
 * What a modal dialog needs besides its markup: focus moves in when it opens,
 * Tab stays inside, Escape asks to close, and focus goes back to what opened it.
 * `onOpen` runs once the dialog is on screen.
 */
export function useDialog(
  isOpen: () => boolean,
  dialog: Ref<HTMLElement | null>,
  onEscape: () => void,
  onOpen: () => void = () => {},
) {
  let opener: HTMLElement | null = null

  /** Keeps Tab and Shift+Tab inside the dialog. */
  const trapTab = (event: KeyboardEvent) => {
    const root = dialog.value
    const inside = Array.from(root?.querySelectorAll<HTMLElement>(FOCUSABLE) ?? [])
    if (!root || inside.length === 0) {
      event.preventDefault()
      root?.focus()
      return
    }
    const first = inside[0]
    const last = inside[inside.length - 1]
    const active = document.activeElement
    if (event.shiftKey && (active === first || active === root || !root.contains(active))) {
      event.preventDefault()
      last.focus()
    } else if (!event.shiftKey && (active === last || !root.contains(active))) {
      event.preventDefault()
      first.focus()
    }
  }

  const onKey = (event: KeyboardEvent) => {
    if (event.key === 'Tab') return trapTab(event)
    if (event.key === 'Escape') onEscape()
  }

  watch(isOpen, async (open) => {
    if (!open) {
      window.removeEventListener('keydown', onKey)
      // Back to what opened the dialog.
      opener?.focus()
      opener = null
      return
    }
    opener = document.activeElement instanceof HTMLElement ? document.activeElement : null
    window.addEventListener('keydown', onKey)
    await nextTick()
    dialog.value?.focus()
    onOpen()
  })
  onUnmounted(() => window.removeEventListener('keydown', onKey))
}
