import { describe, expect, it, vi } from 'vitest'
import { render } from 'svelte/server'

vi.mock('@tauri-apps/api/event', () => ({ listen: async () => () => {} }))
vi.mock('@tauri-apps/api/core', () => ({ invoke: () => Promise.reject(new Error('no tauri')) }))

import TopBar from './TopBar.svelte'

/** The opening tag of the button whose label is `label`. */
function buttonTag(html: string, label: string): string {
  const re = new RegExp(`<button[^>]*>(?:(?!</button>)[\\s\\S])*?${label}(?:(?!</button>)[\\s\\S])*?</button>`)
  const m = re.exec(html)
  if (!m) throw new Error(`no ${label} button in ${html}`)
  return m[0].slice(0, m[0].indexOf('>') + 1)
}

describe('TopBar', () => {
  it('Stop is enabled even when idle and disconnected; Fire is not', () => {
    const { body } = render(TopBar, { props: { version: '0.0.0' } })
    expect(buttonTag(body, 'Stop')).not.toMatch(/disabled/)
    expect(buttonTag(body, 'Fire')).toMatch(/disabled/)
    expect(buttonTag(body, 'Connect')).not.toMatch(/disabled/)
  })
})
