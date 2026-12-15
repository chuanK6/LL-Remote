import type { Page } from '@playwright/test'
import { defaultStream, emptySnapshot, type AppSnapshot, type IncomingControl, type SessionPatch } from '../../src/types'

// Only the Playwright page receives this bridge. No system commands, network or user data.
export function desktopState() {
  const state = emptySnapshot()
  Object.assign(state.preferences, { firstConnectionComplete: true, setupComplete: true })
  Object.assign(state.account, { username: '界面测试', authenticated: true, localName: '我的电脑' })
  Object.assign(state.sunshine, { accountInitialized: true, credentialValid: true })
  return state
}
export function streamingState() {
  const state = desktopState()
  Object.assign(state.session, {
    id: 'test-session', deviceName: '笔记本 & 设计工作站'.repeat(12), stage: 'streaming',
    preferences: defaultStream(), extensionAvailable: true,
    privacyScreen: { available: true, pending: false, mode: 'disabled', wallpaper: 1, error: null },
  })
  return state
}
export async function desktopWindow(page: Page, label: 'main' | 'session-controls' | 'session-annotation',
  snapshot: AppSnapshot, incoming?: IncomingControl) {
  await page.addInitScript(({ label, snapshot, incoming }) => {
    const { session } = snapshot
    let listener = 0
    Object.assign(window, {
      isTauri: true,
      __TAURI_INTERNALS__: {
        metadata: { currentWindow: { label } },
        transformCallback: () => ++listener,
        invoke: async (name: string, args: { patch?: SessionPatch; preferences?: object }) => {
          switch (name) {
            case 'plugin:event|listen': return listener
            case 'plugin:event|unlisten': return
            case 'bootstrap':
            case 'refresh_state': return structuredClone(snapshot)
            case 'direct_addresses': return ['192.0.2.10']
            case 'get_incoming_control': return incoming || { count: 0 }
            case 'get_signin_status': return { username: snapshot.account.username, expiresAt: '2099-12-31T00:00:00Z', availableAt: '2099-12-30T22:00:00Z' }
            case 'get_local_server_passwords': return { connectionPassword: 'preview-only', webPassword: 'test-only' }
            case 'check_for_update': return null
            case 'layout_session_controls': return false
            case 'layout_annotation_width_picker': return
            case 'save_preferences':
              await new Promise(resolve => setTimeout(resolve, 350))
              Object.assign(snapshot.preferences, args.preferences)
              return structuredClone(snapshot)
            case 'update_session':
              if (args.patch?.kind === 'quality') {
                const { width, height, fps, bitrateKbps } = args.patch
                Object.assign(session.preferences!, { width, height, fps, bitrateKbps })
              }
              if (args.patch?.kind === 'annotation' && args.patch.width) session.annotation.width = args.patch.width
              return structuredClone(session)
            case 'get_session': return structuredClone(session)
            default: throw new Error('未提供的测试命令 ' + name)
          }
        },
      },
    })
  }, { label, snapshot, incoming })
}
