import pkg from '../package.json' with { type: 'json' }
import { defaultShortcuts, type Shortcuts } from './shortcuts'

export interface AppError { code: string; message: string; retryable: boolean; reauthenticate: boolean }
export type MouseMode = 'game' | 'office'
export type WindowMode = 'fullscreen' | 'windowed' | 'borderless'
export type WindowAspect = 'stream' | '16:9' | '16:10' | '4:3' | '21:9'
export interface AudioOutputs { devices: string[]; defaultDevice: string | null }
export interface StreamPreferences {
  width: number; height: number; fps: number; bitrateKbps: number
  codec: 'auto' | 'h264' | 'hevc' | 'av1'; windowMode: WindowMode; windowAspect: WindowAspect; mouseMode: MouseMode
  audioConfig: 'stereo' | '5.1' | '7.1'; hostAudio: boolean; volume: number; muted: boolean
  audioDevice: string; captureKeys: 'fullscreen' | 'always' | 'never'; gamepad: boolean; vsync: boolean
}
export interface GeneralPreferences {
  preventSleep: boolean; keepDisplayAwake: boolean; autostart: boolean; keepRunningInTrayOnClose: boolean
  rememberLogin: boolean; autoRetry: boolean; acceptClipboard: boolean; acceptFileTransfer: boolean; alwaysAcceptControl: boolean; automaticRoleSwitch: boolean; showFloatBall: boolean; reuseExisting: boolean
}
export interface Preferences extends GeneralPreferences {
  virtualDisplay: boolean; virtualDisplayWidth: number; virtualDisplayHeight: number; virtualDisplayRefreshRate: number
  shortcuts: Shortcuts
  acceptControl: boolean
  showPerformanceMonitor: boolean
  setupComplete: boolean; onboardingComplete: boolean; firstConnectionComplete: boolean; sunshineUsername: string | null; moonlightImported: boolean; stream: StreamPreferences
}
export interface Account {
  username: string | null; authenticated: boolean; quotaMinutes: number | null
  quotaState: string; updatedAt: string | null; localCode: string | null; localName: string | null
  localVpnAddress: string | null
  serverRunning: boolean; protocolSupported: boolean
}
export interface SigninStatus {
  username: string
  expiresAt: string | null
  availableAt: string | null
}
export type DirectAccess = 'lan' | 'internet'
export interface DirectAcceptance { access: DirectAccess; address: string; port: number }
export interface PublishedApp { id: string; name: string }
export interface Device {
  id: string; hostName: string; displayName: string; source: string; natId: string | null
  accountHostName?: string | null; sunshineHostName?: string | null; directAddress?: string | null
  uuid: string | null; address: string | null; peerCode: string | null
  status: string; networkConnected: boolean; accountOnline?: boolean; serviceReady: boolean | null; observedAt: string | null; lastConnectedAt: string | null
  historyFallbackHidden?: boolean
  favorite: boolean; note: string; wallpaper: string | null; credentialRef: string | null
  credentialState: string; preferences: StreamPreferences; apps: PublishedApp[]; quickApps: string[]
}
export interface HistoryEntry {
  id: string; deviceId: string | null; peerCode: string | null; connectedAt: string
  method: string; result: string; errorCode: string | null
}
export interface ComponentStatus { name: string; available: boolean; running: boolean; ready: boolean; owned: boolean; version: string; detail: string }
export interface UpdateInfo {
  version: string
  notes: string
  publishedAt: string | null
  installer: { size: number; sha256: string } | null
}
export interface UpdateProgress {
  phase: 'downloading' | 'verifying' | 'installing'
  received: number
  total: number
}
export interface SunshineSettings {
  outputName: string; audioSink: string; adapterName: string
  gamepadDriver: string; gamepad: string
}
export interface SunshineDeviceOption { value: string; label: string }
export interface SunshineDeviceOptions {
  outputs: SunshineDeviceOption[]; audioSinks: SunshineDeviceOption[]; adapters: SunshineDeviceOption[]
}
export interface SunshineStatus {
  compatibilityEncoder?: boolean
  running: boolean; ready: boolean; accountInitialized: boolean; accountUsername: string | null; credentialValid: boolean
  external: boolean; port: number; locale: string; apps: PublishedApp[]
  pendingPairings: { id: string; name: string }[]; config: SunshineSettings; devices: SunshineDeviceOptions
}
export interface Metrics {
  fps: number | null; bitrateMbps: number | null; networkMs: number | null
  decodeMs: number | null; renderMs: number | null; droppedPercent: number | null; updatedAt: string | null
}
export interface SessionSnapshot {
  restoreWindowMode?: Exclude<WindowMode, 'fullscreen'> | null
  id: string | null; deviceId: string | null; deviceName: string | null; stage: string; attempt: number
  app: string | null; pin: string | null; error: AppError | null; preferences: StreamPreferences | null
  startedAt: string | null; metrics: Metrics; extensionAvailable: boolean; localAcceptancePaused: boolean
  viewing: boolean
  annotation: AnnotationState
  privacyScreen?: PrivacyScreenState
  sharing?: { available: boolean; open: boolean; error: string }
  requestedDeviceId?: string | null; direct?: boolean
  hostIdentityPrompt?: HostIdentityPrompt | null
}
export interface HostIdentityPrompt { hostName: string; recentDeviceName: string; lastConnectedAt: string | null }
export type PrivacyMode = 'disabled' | 'wallpaper' | 'off'
export interface PrivacyScreenState {
  virtualPrivacy?: boolean; virtualActive?: boolean; physicalPending?: boolean
  refreshAvailable?: boolean; videoState?: 'checking' | 'resetting' | 'refreshing' | 'stalled' | 'rendering' | null
  wakeId?: number; noFramesAfterWake?: boolean
  available: boolean; pending: boolean; mode: PrivacyMode | null; wallpaper: number | null; error: string | null
}
export interface AnnotationState {
  available: boolean; toolbarOpen: boolean; tool: 'pen' | 'pan'; color: string; width: number; zoom: number; strokes: number; message: string | null
  renderMode?: 'local' | 'captured'
}
export interface AnnotationHostStatus { ready: boolean; address?: string | null; port: number | null; error: string | null }
export interface IncomingControl {
  count: number
  startedAt: string | null
  deviceName: string | null
}
export interface AppSnapshot {
  version: string; portable: boolean; dataDirectory: string; preferences: Preferences; account: Account
  devices: Device[]; history: HistoryEntry[]; sunshine: SunshineStatus; session: SessionSnapshot
  directAcceptance?: DirectAcceptance | null
  annotationHost?: AnnotationHostStatus
  virtualDisplay?: VirtualDisplayStatus
  components: ComponentStatus[]; powerStatus: string; storageWarning: string | null; directoryRefreshFailed?: boolean
}
export interface DeviceEdit { deviceId: string; displayName: string; favorite: boolean; note: string; wallpaperPath: string | null; resetWallpaper: boolean }
export interface ConnectRequest { deviceId?: string; peerCode?: string; password?: string; app?: string; address?: string; direct?: boolean; viewing?: boolean }
export type SessionPatch =
  | { kind: 'sharing'; open: boolean }
  | { kind: 'reconnectVideo'; wakeId: number }
  | { kind: 'privacyScreen'; mode: PrivacyMode | 'query' | 'retry' | 'wake' | 'refresh'; wallpaper: number }
  | { kind: 'annotation'; action: 'pen' | 'pan' | 'clear' | 'undo' | 'retry'; color?: string; width?: number }
  | { kind: 'view'; action: 'zoomIn' | 'zoomOut' | 'reset' }
  | { kind: 'viewing'; enabled: boolean }
  | { kind: 'quality'; width: number; height: number; fps: number; bitrateKbps: number }
  | { kind: 'resolution'; width: number; height: number }
  | { kind: 'bitrate'; bitrateKbps: number }
  | { kind: 'fps'; fps: number }
  | { kind: 'mouse'; mode: MouseMode }
  | { kind: 'window'; mode: WindowMode }
  | { kind: 'windowAspect'; aspect: WindowAspect }
  | { kind: 'audio'; volume: number; muted: boolean; device: string; hostAudio: boolean }
export interface Diagnostic { name: string; status: string; detail: string }

export interface VirtualDisplayOptions { enabled: boolean; width: number; height: number; refreshRate: number }
export interface VirtualDisplayStatus {
  driverInstalled: boolean; driverManaged: boolean; active: boolean; recoveryPending: boolean
  compatibleDeviceCount?: number | null; llDevicePresent?: boolean; deviceEnabled?: boolean
  bootDisabled?: boolean | null
  status: string; error: string | null; width: number; height: number; refreshRate: number; scalePercent?: number | null
}

export const defaultStream = (): StreamPreferences => ({ width: 1920, height: 1080, fps: 60, bitrateKbps: 15000, codec: 'auto', windowMode: 'windowed', windowAspect: 'stream', mouseMode: 'office', audioConfig: 'stereo', hostAudio: false, volume: 75, muted: false, audioDevice: '', captureKeys: 'fullscreen', gamepad: true, vsync: true })
export const defaultPreferences = (): Preferences => ({ preventSleep: true, keepDisplayAwake: false, virtualDisplay: false, virtualDisplayWidth: 1920, virtualDisplayHeight: 1080, virtualDisplayRefreshRate: 60, shortcuts: defaultShortcuts(), autostart: false, keepRunningInTrayOnClose: true, rememberLogin: true, autoRetry: true, acceptClipboard: true, acceptFileTransfer: true, acceptControl: false, alwaysAcceptControl: false, automaticRoleSwitch: false, showPerformanceMonitor: false, showFloatBall: true, setupComplete: false, onboardingComplete: false, firstConnectionComplete: false, sunshineUsername: null, reuseExisting: true, moonlightImported: false, stream: defaultStream() })
export const emptyMetrics = (): Metrics => ({ fps: null, bitrateMbps: null, networkMs: null, decodeMs: null, renderMs: null, droppedPercent: null, updatedAt: null })
export const defaultAnnotation = (): AnnotationState => ({ available: false, toolbarOpen: false, tool: 'pan', color: '#ff4d4f', width: 4, zoom: 1, strokes: 0, message: null })
export const emptySession = (): SessionSnapshot => ({ id: null, deviceId: null, deviceName: null, stage: 'idle', attempt: 0, app: null, pin: null, error: null, preferences: null, startedAt: null, metrics: emptyMetrics(), extensionAvailable: false, localAcceptancePaused: false, viewing: false, annotation: defaultAnnotation(), hostIdentityPrompt: null })
export const emptySnapshot = (): AppSnapshot => ({ version: pkg.version, portable: false, dataDirectory: '', preferences: defaultPreferences(), account: { username: null, authenticated: false, quotaMinutes: null, quotaState: 'unknown', updatedAt: null, localCode: null, localName: null, localVpnAddress: null, serverRunning: false, protocolSupported: false }, devices: [], history: [], sunshine: { running: false, ready: false, accountInitialized: false, accountUsername: null, credentialValid: false, external: false, port: 47990, locale: 'zh', apps: [], pendingPairings: [], config: { outputName: '', audioSink: '', adapterName: '', gamepadDriver: 'all', gamepad: 'x360' }, devices: { outputs: [], audioSinks: [], adapters: [] } }, session: emptySession(), components: [], powerStatus: '正在检查', storageWarning: null })
