import type { Page } from '@playwright/test'
import type { Shortcuts, ShortcutAction } from '../../src/shortcuts'
import { defaultStream, emptySnapshot, type AppSnapshot, type IncomingControl, type SessionPatch, type UpdateInfo } from '../../src/types'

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
  snapshot: AppSnapshot, incoming?: IncomingControl, update: UpdateInfo | null = null) {
  await page.addInitScript(({ label, snapshot, incoming, update }) => {
    const { session } = snapshot
    let listener = 0
    Object.assign(window, {
      isTauri: true,
      __TAURI_INTERNALS__: {
        metadata: { currentWindow: { label } },
        transformCallback: () => ++listener,
        invoke: async (name: string, args: { patch?: SessionPatch; preferences?: object; deviceId?: string; shortcuts?: Shortcuts; action?: ShortcutAction; sessionId?: string }) => {
          switch (name) {
            case 'plugin:event|listen': return listener
            case 'plugin:event|unlisten': return
            case 'bootstrap':
            case 'refresh_state': return structuredClone(snapshot)
            case 'direct_addresses': return ['192.0.2.10']
            case 'get_incoming_control': return incoming || { count: 0 }
            case 'get_signin_status': return { username: snapshot.account.username, expiresAt: '2099-12-31T00:00:00Z', availableAt: '2099-12-30T22:00:00Z' }
            case 'get_local_server_passwords': return { connectionPassword: 'preview-only', webPassword: 'test-only' }
            case 'check_for_update': return update
            case 'layout_session_controls': return false
            case 'session_controls_state': return { shortcuts: snapshot.preferences.shortcuts, performanceEnabled: false, panel: null }
            case 'save_shortcuts':
              snapshot.preferences.shortcuts = structuredClone(args.shortcuts!)
              return structuredClone(snapshot)
            case 'trigger_shortcut':
              window.dispatchEvent(new CustomEvent('test-shortcut', { detail: args }))
              return
            case 'layout_annotation_width_picker': return
            case 'restore_retained_display':
              if (snapshot.preferences.virtualDisplay || !snapshot.virtualDisplay?.deviceEnabled) {
                throw new Error('无可恢复的旧设备')
              }
              snapshot.virtualDisplay.deviceEnabled = false
              return structuredClone(snapshot)
            case 'save_preferences':
              await new Promise(resolve => setTimeout(resolve, 350))
              Object.assign(snapshot.preferences, args.preferences)
              return structuredClone(snapshot)
            case 'update_session':
              if (args.patch?.kind === 'window') {
                if (session.preferences!.windowMode !== 'fullscreen') session.restoreWindowMode = session.preferences!.windowMode
                session.preferences!.windowMode = args.patch.mode
              }
              if (args.patch?.kind === 'audio') {
                const { volume, muted, hostAudio, device } = args.patch
                Object.assign(session.preferences!, { volume, muted, hostAudio, audioDevice: device })
              }
              if (args.patch?.kind === 'reconnectVideo' && session.privacyScreen?.wakeId === args.patch.wakeId) {
                Object.assign(session.privacyScreen, { wakeId: 0, videoState: null, error: null })
              }
              if (args.patch?.kind === 'privacyScreen' && session.privacyScreen?.virtualPrivacy) {
                const privacy = session.privacyScreen
                if (args.patch.mode === 'off') Object.assign(privacy, { mode: 'off', virtualActive: true })
                if (args.patch.mode === 'refresh' && privacy.mode === 'off' && privacy.refreshAvailable) {
                  Object.assign(privacy, { videoState: 'stalled', error: '未确认画面更新，请暂停键鼠操作。' })
                }
                if (args.patch.mode === 'wake') {
                  const failed = !privacy.physicalPending
                  Object.assign(privacy, { mode: 'disabled', videoState: null, wakeId: failed ? 0 : 1, virtualActive: failed, physicalPending: failed,
                    error: failed ? '实体屏尚未确认可用，已解除输入保护。可重试开启显示器。' : null })
                }
              }
              if (args.patch?.kind === 'quality') {
                const { width, height, fps, bitrateKbps } = args.patch
                Object.assign(session.preferences!, { width, height, fps, bitrateKbps })
              }
              if (args.patch?.kind === 'annotation' && args.patch.width) session.annotation.width = args.patch.width
              return structuredClone(session)
            case 'get_session': return structuredClone(session)
            case 'moonlight_audio_outputs': return { devices: ['扬声器 (USB)', '耳机 (无线)'], defaultDevice: '扬声器 (USB)' }
            case 'save_stream_preferences': {
              const target = args.deviceId ? snapshot.devices.find(device => device.id === args.deviceId)!.preferences : snapshot.preferences.stream
              Object.assign(target, args.preferences)
              return structuredClone(snapshot)
            }
            default: throw new Error('未提供的测试命令 ' + name)
          }
        },
      },
    })
  }, { label, snapshot, incoming, update })
}
