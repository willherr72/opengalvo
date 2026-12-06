export type ToastKind = 'info' | 'error' | 'warning'
export interface Toast {
  id: number
  kind: ToastKind
  text: string
}

export const toasts = $state<{ list: Toast[] }>({ list: [] })
let next = 1

/** Show a toast. Warnings persist until dismissed; others fade after a few seconds. */
export function toast(kind: ToastKind, text: string): void {
  const id = next++
  toasts.list.push({ id, kind, text })
  if (kind !== 'warning') setTimeout(() => dismissToast(id), kind === 'error' ? 9000 : 4000)
}

export function dismissToast(id: number): void {
  const k = toasts.list.findIndex((t) => t.id === id)
  if (k >= 0) toasts.list.splice(k, 1)
}
