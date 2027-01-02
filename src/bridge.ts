import { convertFileSrc, invoke, isTauri } from '@tauri-apps/api/core'
import { listen, type UnlistenFn } from '@tauri-apps/api/event'
import type { AppError, AppSnapshot, AudioOutputs, ConnectRequest, DeviceEdit, Diagnostic, DirectAccess, GeneralPreferences, IncomingControl, SessionPatch, SessionSnapshot, SigninStatus, StreamPreferences, SunshineSettings, VirtualDisplayOptions } from './types'
import { previewSnapshot } from './preview'
import type { UpdateInfo, UpdateProgress } from './types'
import type { ShortcutAction, Shortcuts } from './shortcuts'

export const native = isTauri()
const desktopRequired = { code: 'DESKTOP_REQUIRED', message: '此操作需要在 Windows 桌面版 LL远程中完成。', retryable: false, reauthenticate: false }
const browserSnapshot = previewSnapshot()
const call = <T>(command: string, args?: Record<string, unknown>): Promise<T> => native ? invoke<T>(command, args) : Promise.reject(desktopRequired)

export const bridge = {
  saveShortcuts: async (shortcuts: Shortcuts): Promise<AppSnapshot> => {
    // A spread of the settings still contains Vue proxies for individual keys.
    const bindings = Object.fromEntries(
      Object.entries(shortcuts).map(([action, binding]) => [action, { ...binding }]),
    ) as Shortcuts
    if (native) return call('save_shortcuts', { shortcuts: bindings })
    browserSnapshot.preferences.shortcuts = bindings
    return structuredClone(browserSnapshot)
  },
  triggerShortcut: (action: ShortcutAction, sessionId?: string) => call<void>('trigger_shortcut', { action, sessionId }),
  snapshot: (): Promise<AppSnapshot> => native ? call('bootstrap') : Promise.resolve(structuredClone(browserSnapshot)),
  checkForUpdate: () => call<UpdateInfo | null>('check_for_update'),
  installUpdate: (version: string, sha256: string) => call<void>('install_update', { version, sha256 }),
  cancelUpdate: () => call<boolean>('cancel_update'),
  listenUpdateProgress: (handler: (progress: UpdateProgress) => void) =>
    listen<UpdateProgress>('ll:update-progress', event => handler(event.payload)),
  openReleasePage: () => call<void>('open_release_page'),
  refresh: (): Promise<AppSnapshot> => native ? call('refresh_state') : Promise.resolve(structuredClone(browserSnapshot)),
  login: (username: string, password: string, remember: boolean) => call<AppSnapshot>('login_jiaoyue', { username, password, remember }),
  authorize: (password: string) => call<AppSnapshot>('authorize_jiaoyue', { password }),
  logout: () => call<AppSnapshot>('logout_jiaoyue'),
  sunshineAccount: (username: string, password: string, confirmPassword: string, mode: string) => call<AppSnapshot>('setup_sunshine', { username, password, confirmPassword, mode }),
  sunshineControl: (action: string) => call<AppSnapshot>('control_sunshine', { action }),
  acceptControl: (enabled: boolean, password: string, webPassword = '') => call<AppSnapshot>('set_accept_control', { enabled, password, webPassword }),
  retryAnnotationHost: () => call<AppSnapshot>('retry_annotation_host'),
  setVirtualDisplay: (options: VirtualDisplayOptions) => call<AppSnapshot>('set_virtual_display', { options }),
  restoreRetainedDisplay: () => call<AppSnapshot>('restore_retained_display'),
  localServerPasswords: () => call<{ connectionPassword: string; webPassword: string }>('get_local_server_passwords'),
  sunshinePair: (pin: string, name: string, pairingId: string) => call<AppSnapshot>('confirm_sunshine_pin', { pin, name, pairingId }),
  sunshineSettings: (settings: SunshineSettings, restart: boolean) => call<AppSnapshot>('save_sunshine_settings', { settings, restart }),
  savePreferences: async (preferences: Partial<GeneralPreferences>): Promise<AppSnapshot> => {
    if (native) return call('save_preferences', { preferences })
    // Only nonsystem preferences are mutable in a labeled browser preview.
    Object.assign(browserSnapshot.preferences, preferences, { autostart: false, alwaysAcceptControl: false })
    return structuredClone(browserSnapshot)
  },
  editDevice: async (edit: DeviceEdit): Promise<AppSnapshot> => {
    if (native) return call('edit_device', { edit })
    const device = browserSnapshot.devices.find(d => d.id === edit.deviceId)
    if (device) { device.displayName = edit.displayName; device.favorite = edit.favorite; device.note = edit.note; if (edit.resetWallpaper) device.wallpaper = null }
    return structuredClone(browserSnapshot)
  },
  deleteDevice: async (deviceId: string): Promise<AppSnapshot> => {
    if (native) return call('delete_device', { deviceId })
    const online = browserSnapshot.devices.find(device => device.id === deviceId && device.accountOnline)
    browserSnapshot.devices = browserSnapshot.devices.filter(device => device.id !== deviceId)
    browserSnapshot.history = browserSnapshot.history.filter(entry => entry.deviceId !== deviceId)
    if (online) {
      const name = online.accountHostName || online.hostName
      browserSnapshot.devices.push({ ...online, id: crypto.randomUUID(), displayName: name, hostName: name,
        uuid: null, note: '', favorite: false, wallpaper: null, lastConnectedAt: null, apps: [], quickApps: ['Desktop'],
        preferences: structuredClone(browserSnapshot.preferences.stream) })
    }
    return structuredClone(browserSnapshot)
  },
  deleteHistoryEntry: async (recordId: string): Promise<AppSnapshot> => {
    if (native) return call('delete_history_entry', { recordId })
    const record = browserSnapshot.history.find(entry => entry.id === recordId)
    const savedId = recordId.startsWith('saved-') ? recordId.slice('saved-'.length) : null
    const deviceId = record ? record.deviceId : savedId
    const device = browserSnapshot.devices.find(device => device.id === deviceId)
    if (device && (record || !browserSnapshot.history.some(entry => entry.deviceId === device.id))) device.historyFallbackHidden = true
    browserSnapshot.history = browserSnapshot.history.filter(entry => entry.id !== recordId)
    return structuredClone(browserSnapshot)
  },
  audioOutputs: () => call<AudioOutputs>('moonlight_audio_outputs'),
  saveStream: async (deviceId: string | null, preferences: StreamPreferences): Promise<AppSnapshot> => {
    if (native) return call('save_stream_preferences', { deviceId, preferences })
    const device = browserSnapshot.devices.find(candidate => candidate.id === deviceId)
    if (device) device.preferences = { ...preferences }
    else if (!deviceId) browserSnapshot.preferences.stream = { ...preferences }
    return structuredClone(browserSnapshot)
  },
  saveQuickApps: (deviceId: string, apps: string[]) => call<AppSnapshot>('save_quick_apps', { deviceId, apps }),
  associateHost: (deviceId: string, natId: string) => call<AppSnapshot>('associate_host', { deviceId, natId }),
  connect: (request: ConnectRequest) => call<SessionSnapshot>('connect_device', { request }),
  connectDirect: ({ deviceId, address, app, viewing = false }: ConnectRequest) => call<SessionSnapshot>('connect_direct', { deviceId, address, app, viewing }),
  directAddresses: () => call<string[]>('direct_addresses'),
  setDirectAcceptance: (access: DirectAccess | null, address: string | null) => call<AppSnapshot>('set_direct_acceptance', { access, address }),
  roleSwitchDecision: (sessionId: string, enabled: boolean) => call<void>('resolve_role_switch', { sessionId, enabled }),
  hostIdentityDecision: (sessionId: string, sameHost: boolean, note: string) => call<void>('resolve_host_identity', { sessionId, sameHost, note }),
  cancel: () => call<SessionSnapshot>('cancel_connection'),
  disconnect: (sessionId: string) => call<SessionSnapshot>('disconnect_session', { sessionId }),
  disconnectDevice: (deviceId: string) => call<AppSnapshot>('disconnect_device', { deviceId }),
  updateSession: (sessionId: string, patch: SessionPatch) => call<SessionSnapshot>('update_session', { sessionId, patch }),
  setAnnotationToolbar: (sessionId: string, open: boolean) => call<SessionSnapshot>('set_annotation_toolbar', { sessionId, open }),
  session: () => call<SessionSnapshot>('get_session'),
  sessionControlsState: (sessionId: string) =>
    call<{ shortcuts: Shortcuts; performanceEnabled: boolean; panel: ShortcutAction | null }>('session_controls_state', { sessionId }),
  showRemoteWindow: () => call<void>('show_remote_window'),
  incomingControl: () => call<IncomingControl>('get_incoming_control'),
  disconnectIncomingControl: () => call<void>('disconnect_incoming_control'),
  showSession: () => call<void>('show_session_controls'),
  diagnostics: (deviceId: string | null) => call<Diagnostic[]>('run_diagnostics', { deviceId }),
  refreshApps: (deviceId: string) => call<AppSnapshot>('refresh_device_apps', { deviceId }),
  openAdvanced: (app: string, deviceId: string | null = null) => call<string | null>('open_advanced', { app, deviceId }),
  openSignin: async () => { if (native) await call('open_signin'); else window.open('https://www.natpierce.cn/pc/sign/index.html', '_blank', 'noopener,noreferrer') },
  signinStatus: () => call<SigninStatus | null>('get_signin_status'),
  listenSigninUpdated: (handler: () => void) => listen('ll:signin-updated', handler),
  wallpaper: async (relative: string): Promise<string> => native ? convertFileSrc(await call<string>('wallpaper_path', { relative })) : relative,
  previewWallpaper: (path: string) => call<string>('preview_wallpaper', { path }),
  quit: (stopAccepting: boolean) => call<void>('quit_app', { stopAccepting }),
  listenSnapshot: (handler: (snapshot: AppSnapshot) => void): Promise<UnlistenFn> => native ? listen<AppSnapshot>('ll:snapshot', event => handler(event.payload)) : Promise.resolve(() => {}),
  listenSession: (handler: (session: SessionSnapshot) => void): Promise<UnlistenFn> => native ? listen<SessionSnapshot>('ll:session', event => handler(event.payload)) : Promise.resolve(() => {}),
  listenIncomingControl: (handler: (control: IncomingControl) => void): Promise<UnlistenFn> => listen<IncomingControl>('ll:incoming-control', event => handler(event.payload)),
  listenOperationError: (handler: (error: AppError) => void): Promise<UnlistenFn> => native ? listen<AppError>('ll:operation-error', event => handler(event.payload)) : Promise.resolve(() => {}),
}
