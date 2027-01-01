<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from 'vue'
import { invoke } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import { getCurrentWindow } from '@tauri-apps/api/window'
import { Check, FolderSync, Image as ImageIcon, Maximize, Minimize, Monitor, MonitorOff, RefreshCw } from 'lucide-vue-next'
import { ChevronLeft, ChevronRight, LayoutGrid, LogOut, Mouse, PanelTop, Pencil, Shield, SlidersHorizontal, Volume2, Wrench, X } from 'lucide-vue-next'
import { bridge, native } from '../bridge'
import { normalizeError, stageLabel } from '../domain'
import { eventAction, type ShortcutAction, type Shortcuts } from '../shortcuts'
import { defaultStream, emptySession, type PrivacyMode, type SessionPatch, type SessionSnapshot, type WindowAspect, type WindowMode, type MouseMode } from '../types'
import FeedbackMessage from '../components/FeedbackMessage.vue'
import StreamQuality from '../components/StreamQuality.vue'
import ToggleSwitch from '../components/ToggleSwitch.vue'
import logo from '../../src-tauri/icons/128x128.png'
const session = ref(emptySession())
const qualityDraft = ref(defaultStream())
const volume = ref(defaultStream().volume)
const expanded = ref(false)
const menu = [
  { id: 'quality', label: '分辨率、帧率、码率', icon: SlidersHorizontal },
  { id: 'window', label: '调整窗口', icon: PanelTop },
  { id: 'sound', label: '声音', icon: Volume2 },
  { id: 'peripherals', label: '外设', icon: Mouse },
  { id: 'tools', label: '工具', icon: Wrench },
  { id: 'sharing', label: '文件传输', icon: FolderSync },
  { id: 'security', label: '安全', icon: Shield },
  { id: 'more', label: '更多', icon: LayoutGrid },
] as const
type Page = typeof menu[number]
const page = ref<Page['id'] | null>(null)
const menuButtons = ref<HTMLElement>()
const backButton = ref<HTMLButtonElement>()
const panelBody = ref<HTMLElement>()
const pageTitle = computed(() => menu.find(item => item.id === page.value)?.label)
const windowModes = { windowed: '窗口', borderless: '无边框' } as const
const windowLabels: Record<WindowMode, string> = { ...windowModes, fullscreen: '全屏' }
const fullscreen = computed(() => session.value.preferences?.windowMode === 'fullscreen')
const windowAspects: Record<WindowAspect, string> = { stream: '跟随串流', '16:9': '16:9', '16:10': '16:10', '4:3': '4:3', '21:9': '21:9' }
const mouseModes: Record<MouseMode, string> = { office: '办公鼠标', game: '游戏鼠标' }
type Edge = 'left' | 'right' | 'top' | 'bottom'
const dockedEdge = ref<Edge>('right')
const dragging = ref(false)
const applying = ref(false)
const layingOut = ref(false)
const disconnecting = ref(false)
const performanceEnabled = ref(false)
const shortcuts = ref<Shortcuts>()
const savingPerformance = ref(false)
const error = ref('')
const privacyMode = ref<PrivacyMode>('wallpaper')
const privacyWallpaper = ref(1)
const privacy = computed(() => session.value.privacyScreen)
const privacyEnabled = computed(() => privacy.value?.mode === 'wallpaper' || privacy.value?.mode === 'off')
const virtualOff = computed(() => privacy.value?.virtualPrivacy && privacy.value.mode === 'off')
const virtualStandby = computed(() => privacy.value?.virtualPrivacy && privacyMode.value === 'off')
const canWake = computed(() => virtualOff.value || (!privacyEnabled.value && (privacy.value?.virtualActive || privacy.value?.physicalPending)))
const physicalReturn = computed(() => privacy.value?.available && privacy.value.virtualPrivacy
  && privacy.value.mode === 'disabled' && !canWake.value && !!privacy.value.wakeId)
const reconnectBlock = computed(() => session.value.sharing?.open ? '请先完成传输并关闭文件传输窗口。'
  : session.value.annotation.toolbarOpen || session.value.annotation.strokes ? '请先清空标注并关闭画笔。' : '')
const hostAudioBlock = computed(() => reconnectBlock.value ||
  (privacyEnabled.value || privacy.value?.pending || canWake.value ? '请先解除隐私屏并恢复显示器。' : ''))
const privacyStatus = computed(() => {
  if (session.value.stage === 'reconnecting') return '正在重连…'
  if (privacy.value?.videoState === 'refreshing') return '正在刷新…'
  if (privacy.value?.pending) return virtualStandby.value ? '正在切换…' : '正在应用…'
  if (privacy.value?.videoState === 'resetting') return '正在恢复画面…'
  if (privacy.value?.videoState === 'checking') return '正在确认画面…'
  if (privacy.value?.videoState === 'stalled') return '画面未更新'
  if (virtualOff.value) return '仅虚拟屏'
  if (privacy.value?.mode === 'off') return '已待机'
  if (privacy.value?.mode === 'wallpaper') return '壁纸保护中'
  return '已关闭'
})
const privacyChanged = computed(() => privacy.value?.mode !== privacyMode.value
  || (privacyMode.value === 'wallpaper' && privacyWallpaper.value !== privacy.value?.wallpaper))
const privacyImages = import.meta.glob<string>('../assets/privacy-previews/*.jpg', {
  eager: true, query: '?url', import: 'default',
})
const wallpaperUrl = (number: number) => privacyImages[`../assets/privacy-previews/${number}.jpg`]
function stepWallpaper(direction: number, focus = false) {
  privacyWallpaper.value = (privacyWallpaper.value - 1 + direction + 13) % 13 + 1
  if (focus) void nextTick(() => document.querySelector<HTMLButtonElement>('.wallpaper-choice[aria-pressed="true"]')?.focus())
}
const sessionInfo = computed(() => {
  const data = session.value
  const prefs = data.preferences
  const rows = [
    { name: '设备', value: data.deviceName || '—' },
    { name: '连接状态', value: stageLabel(data.stage) },
    { name: '应用', value: data.app || '—' },
  ]
  if (data.stage === 'streaming') rows.push({ name: '操作模式', value: data.viewing ? '仅观看' : '远程控制' })
  if (prefs) rows.push(
    { name: '画面', value: prefs.width + ' × ' + prefs.height + ' · ' + prefs.fps + ' FPS' },
    { name: '设定码率', value: prefs.bitrateKbps / 1000 + ' Mbps' },
    { name: '窗口模式', value: windowLabels[prefs.windowMode] },
  )
  return rows
})
const controlsDisabled = computed(() => !session.value.id || session.value.stage !== 'streaming'
  || !session.value.preferences || applying.value || disconnecting.value)
const qualityChanged = computed(() => {
  const applied = session.value.preferences
  return !!applied && (['width', 'height', 'fps', 'bitrateKbps'] as const).some(key => applied[key] !== qualityDraft.value[key])
})
let polling: ReturnType<typeof setInterval> | undefined
let stopListening: (() => void) | undefined
let stopFocusListener: (() => void) | undefined
let stopDismissListener: (() => void) | undefined
let stopControlsListener: (() => void) | undefined
let pointerOrigin: { id: number; x: number; y: number } | undefined
let moving: Promise<void> | undefined
let suppressClick = false
let closeAfterLayout = false
async function layout(open: boolean) {
  if (layingOut.value) {
    if (!open) closeAfterLayout = true
    return
  }
  if (open === expanded.value) return
  layingOut.value = true
  if (open) error.value = ''
  try {
    if (native) performanceEnabled.value = await invoke<boolean>('layout_session_controls', { expanded: open })
    expanded.value = open
    page.value = null
    if (open) void nextTick(() => menuButtons.value?.querySelector<HTMLButtonElement>('button:enabled')?.focus({ preventScroll: true }))
  } catch (caught) {
    error.value = normalizeError(caught).message
  } finally {
    layingOut.value = false
    if (closeAfterLayout) {
      closeAfterLayout = false
      void layout(false)
    }
  }
}
function moveMenu(event: KeyboardEvent) {
  const buttons = Array.from(menuButtons.value?.querySelectorAll<HTMLButtonElement>('button:enabled') ?? [])
  const index = buttons.indexOf(event.target as HTMLButtonElement)
  if (index < 0) return
  const keyIndex: Record<string, number> = {
    ArrowDown: (index + 1) % buttons.length, ArrowUp: (index + buttons.length - 1) % buttons.length,
    Home: 0, End: buttons.length - 1,
  }
  const target = keyIndex[event.key]
  if (target === undefined) return
  event.preventDefault()
  buttons[target]?.focus()
}
function openPage(next: Page['id']) {
  const preferences = session.value.preferences
  if (next === 'quality' && preferences) qualityDraft.value = { ...preferences }
  if (next === 'sound' && preferences) volume.value = preferences.volume
  error.value = ''
  if (panelBody.value) panelBody.value.scrollTop = 0
  if (next === 'sharing') {
    if (session.value.viewing) error.value = '请先关闭观看模式。'
    else if (!session.value.sharing?.available) error.value = session.value.sharing?.error || '文件传输尚未就绪，请检查两端版本和被控端的通用设置。'
    else void apply({ kind: 'sharing', open: true }).then(ok => { if (ok) void layout(false) })
    return
  }
  page.value = next
  if (next === 'security' && (privacyEnabled.value || canWake.value || physicalReturn.value)) {
    privacyMode.value = privacy.value?.mode === 'wallpaper' ? 'wallpaper' : 'off'
    privacyWallpaper.value = privacy.value?.wallpaper || 1
  }
  if (next === 'security' && !privacy.value?.available && !privacy.value?.pending) {
    void apply({ kind: 'privacyScreen', mode: 'query', wallpaper: privacyWallpaper.value })
  }
  void nextTick(() => backButton.value?.focus())
}
function showMenu() {
  const previous = page.value
  page.value = null
  error.value = ''
  void nextTick(() => menuButtons.value?.querySelector<HTMLElement>(`[data-page="${previous}"]`)?.focus())
}
function escape(event: KeyboardEvent) {
  if (!expanded.value || event.key !== 'Escape' || event.isComposing || event.repeat || event.defaultPrevented) return
  if (event.target instanceof HTMLOptionElement) return
  event.preventDefault()
  if (page.value) showMenu()
  else void layout(false)
}

const shortcutPages = {
  panel: null, window: 'window', windowAspect: 'window', sound: 'sound', peripherals: 'peripherals',
  quality: 'quality', resolution: 'quality', frameRate: 'quality', bitrate: 'quality',
  tools: 'tools', security: 'security', wallpaper: 'security', more: 'more',
} as const satisfies Partial<Record<ShortcutAction, Page['id'] | null>>
const focusControl: Partial<Record<ShortcutAction, string>> = {
  resolution: 'quality-resolution', frameRate: 'quality-fps', bitrate: 'quality-bitrate', windowAspect: 'sessionWindowAspect',
}
async function receiveControls() {
  const id = session.value.id
  if (!id) return
  try {
    const state = await bridge.sessionControlsState(id)
    if (id !== session.value.id) return
    shortcuts.value = state.shortcuts
    performanceEnabled.value = state.performanceEnabled
    const action = state.panel
    if (!action || !(action in shortcutPages)) return
    if (action === 'panel' && expanded.value) { await layout(false); return }
    if (!expanded.value) await layout(true)
    if (!expanded.value || session.value.id !== id) return
    const target = shortcutPages[action as keyof typeof shortcutPages]
    if (!target) return
    if (target !== page.value) openPage(target)
    if (action === 'wallpaper' && !virtualOff.value) privacyMode.value = 'wallpaper'
    await nextTick()
    const control = focusControl[action]
    if (control) document.getElementById(control)?.focus()
    else if (action === 'wallpaper') document.querySelector<HTMLButtonElement>('.wallpaper-choice[aria-pressed="true"]')?.focus()
  } catch (caught) {
    if (session.value.id === id) error.value = normalizeError(caught).message
  }
}
function panelShortcut(event: KeyboardEvent) {
  if (!expanded.value || !shortcuts.value || !session.value.id) return
  const action = eventAction(event, shortcuts.value)
  if (!action || controlsDisabled.value || action === 'display') return
  error.value = ''
  void bridge.triggerShortcut(action, session.value.id).then(() => {
    if (['fullscreen', 'sharing', 'annotation', 'mouse'].includes(action)) void layout(false)
  }).catch(caught => { error.value = normalizeError(caught).message })
}
watch(() => session.value.preferences?.volume, value => {
  if (!applying.value && value !== undefined) volume.value = value
})
async function setPerformanceEnabled(enabled: boolean) {
  const sessionId = session.value.id
  if (!sessionId || controlsDisabled.value || savingPerformance.value) return
  savingPerformance.value = true
  error.value = ''
  try {
    await invoke('set_session_performance_enabled', { sessionId, enabled })
    performanceEnabled.value = enabled
  } catch (caught) {
    error.value = normalizeError(caught).message
  } finally {
    savingPerformance.value = false
  }
}
function openPanel(event: MouseEvent) {
  if (!suppressClick || event.detail === 0) void layout(true)
}
function startDrag(event: PointerEvent) {
  if (event.button !== 0 || !event.isPrimary) return
  suppressClick = false
  pointerOrigin = { id: event.pointerId, x: event.screenX, y: event.screenY }
  const button = event.currentTarget as HTMLElement
  button.setPointerCapture(event.pointerId)
}
function drag(event: PointerEvent) {
  if (!pointerOrigin || !native || event.pointerId !== pointerOrigin.id) return
  if (!dragging.value && Math.hypot(event.screenX - pointerOrigin.x, event.screenY - pointerOrigin.y) < 5) return
  dragging.value = suppressClick = true
  if (!moving) {
    moving = invoke<void>('drag_session_controls', { finished: false })
      .catch(() => {})
      .finally(() => { moving = undefined })
  }
}
async function finishDrag(event: PointerEvent) {
  if (event.pointerId !== pointerOrigin?.id) return
  pointerOrigin = undefined
  if (!dragging.value) return
  await moving
  try {
    dockedEdge.value = await invoke<Edge>('drag_session_controls', { finished: true })
  } catch (caught) {
    error.value = normalizeError(caught).message
  } finally {
    dragging.value = false
  }
}
async function update(operation: (sessionId: string) => Promise<SessionSnapshot>) {
  const id = session.value.id
  if (!id || controlsDisabled.value) return false
  applying.value = true
  error.value = ''
  try {
    session.value = await operation(id)
    return true
  } catch (caught) {
    error.value = normalizeError(caught).message
    return false
  } finally {
    applying.value = false
  }
}
function apply(patch: SessionPatch) {
  return update(id => bridge.updateSession(id, patch))
}
function setPrivacyEnabled(enabled: boolean) {
  return apply({ kind: 'privacyScreen', mode: enabled ? privacyMode.value : 'disabled', wallpaper: privacyWallpaper.value })
}
function reconnectVideo() {
  const wakeId = privacy.value?.wakeId
  if (wakeId && physicalReturn.value && !reconnectBlock.value) void apply({ kind: 'reconnectVideo', wakeId })
}
async function applyQuality() {
  if (!qualityChanged.value) return
  const { width, height, fps, bitrateKbps } = qualityDraft.value
  await apply({ kind: 'quality', width, height, fps, bitrateKbps })
  if (page.value === 'quality' && document.activeElement === document.body) backButton.value?.focus()
}
async function toggleFullscreen() {
  const mode = fullscreen.value ? session.value.restoreWindowMode ?? 'windowed' : 'fullscreen'
  if (await apply({ kind: 'window', mode })) await layout(false)
}
function changeWindowAspect(event: Event) {
  const select = event.target as HTMLSelectElement
  const aspect = select.value as WindowAspect
  return apply({ kind: 'windowAspect', aspect }).then(() => {
    select.value = session.value.preferences?.windowAspect ?? 'stream'
  })
}
async function openAnnotationToolbar() {
  if (session.value.viewing && await update(id => bridge.setAnnotationToolbar(id, true))) {
    await layout(false)
  }
}
async function disconnect() {
  if (!session.value.id || disconnecting.value) return
  disconnecting.value = true
  error.value = ''
  try {
    session.value = await bridge.disconnect(session.value.id)
  } catch (caught) {
    error.value = normalizeError(caught).message
  } finally {
    disconnecting.value = false
  }
}
async function changeAudio(muted: boolean, hostAudio = session.value.preferences?.hostAudio) {
  const preferences = session.value.preferences
  if (!preferences || hostAudio === undefined) return
  await apply({ kind: 'audio', volume: volume.value, muted, device: preferences.audioDevice, hostAudio })
  volume.value = session.value.preferences?.volume ?? preferences.volume
}
onMounted(async () => {
  document.documentElement.classList.add('session-window')
  // A just-applied control may be disabled, returning focus to the document.
  globalThis.addEventListener('keydown', escape)
  if (!native) return
  session.value = await bridge.session()
  stopListening = await bridge.listenSession(value => { session.value = value })
  stopFocusListener = await getCurrentWindow().onFocusChanged(({ payload: focused }) => {
    if (!focused) void layout(false)
  })
  stopDismissListener = await listen('ll:session-controls-dismiss', () => { void layout(false) })
  stopControlsListener = await listen('ll:session-controls-changed', () => { void receiveControls() })
  globalThis.addEventListener('keydown', panelShortcut)
  void receiveControls()
  polling = setInterval(async () => {
    if (!applying.value && !disconnecting.value) session.value = await bridge.session().catch(() => session.value)
  }, 1000)
})
onBeforeUnmount(() => {
  globalThis.removeEventListener('keydown', escape)
  globalThis.removeEventListener('keydown', panelShortcut)
  clearInterval(polling)
  stopListening?.(); stopFocusListener?.(); stopDismissListener?.(); stopControlsListener?.()
})
</script>
<template>
  <div class="session-surface" @pointerdown.self="layout(false)">
    <button v-if="!expanded" class="session-ball" :data-edge="dragging ? undefined : dockedEdge" aria-label="打开会话悬浮球设置"
      :title="error || '会话设置'" :disabled="layingOut"
      @click="openPanel" @pointerdown="startDrag" @pointermove="drag"
      @pointerup="finishDrag" @pointercancel="finishDrag" @lostpointercapture="finishDrag">
      <img :src="logo" alt="" width="22" height="22" draggable="false" />
    </button>
    <section v-else class="settings-panel" aria-label="本次远控设置">
      <header class="panel-header">
        <button v-if="page" ref="backButton" class="header-button" aria-label="返回菜单" @click="showMenu"><ChevronLeft :size="18" /></button>
        <h2 :title="pageTitle || session.deviceName || undefined">{{ pageTitle || session.deviceName || '远控设置' }}</h2>
        <button class="header-button" aria-label="收起悬浮面板" @click="layout(false)"><X :size="16" /></button>
      </header>
      <div ref="panelBody" class="panel-body" :aria-busy="applying || disconnecting">
        <FeedbackMessage :message="error" kind="error" />
        <nav v-if="!page" ref="menuButtons" class="menu-list" aria-label="远控设置菜单" @keydown="moveMenu">
          <button v-for="item in menu" :key="item.id" type="button" class="menu-row" :data-page="item.id"
            :disabled="(item.id === 'quality' && !session.preferences) || (item.id === 'sharing' && applying)" @click="openPage(item.id)">
            <component :is="item.icon" class="row-icon" :size="17" aria-hidden="true" />
            <span>{{ item.id === 'sharing' && applying ? '正在打开文件传输…' : item.label }}</span>
            <ChevronRight v-if="item.id !== 'sharing'" class="row-arrow" :size="15" aria-hidden="true" />
          </button>
          <div class="exit-group">
            <button type="button" class="menu-row fullscreen-row" :disabled="controlsDisabled" @click="toggleFullscreen">
              <component :is="fullscreen ? Minimize : Maximize" class="row-icon" :size="17" aria-hidden="true" />
              <span>{{ fullscreen ? '退出全屏' : '全屏' }}</span>
            </button>
            <button type="button" class="menu-row exit-row" :disabled="disconnecting || !session.id" @click="disconnect">
              <LogOut class="row-icon" :size="17" aria-hidden="true" />
              <span>{{ disconnecting ? '正在退出…' : '退出远控' }}</span>
            </button>
          </div>
        </nav>
        <section v-else-if="page === 'quality'" class="settings-page quality-page" aria-label="画质设置">
          <StreamQuality v-model="qualityDraft" compact :disabled="controlsDisabled" />
          <p class="panel-hint">{{ session.viewing ? '应用画质会短暂重连，并清除本次标注。' : '应用画质后会短暂重连。' }}</p>
          <button type="button" class="primary apply-quality" :disabled="controlsDisabled || !qualityChanged" @click="applyQuality">
            {{ applying ? '正在应用…' : '应用' }}
          </button>
        </section>
        <section v-else-if="page === 'more'" class="settings-page session-details">
          <h3>本次会话</h3>
          <dl>
            <div v-for="row in sessionInfo" :key="row.name">
              <dt>{{ row.name }}</dt><dd :title="row.value">{{ row.value }}</dd>
            </div>
          </dl>
          <p v-if="!session.preferences" class="panel-hint">连接后可查看画质和窗口设置。</p>
        </section>
        <section v-else-if="page === 'window'" class="settings-page" aria-label="窗口设置">
          <h3>窗口模式</h3>
          <div class="segments" role="group" aria-label="窗口模式">
            <button v-for="(name, mode) in windowModes" :key="mode" type="button"
              :class="{ active: session.preferences?.windowMode === mode }" :aria-pressed="session.preferences?.windowMode === mode"
              :disabled="controlsDisabled" @click="apply({ kind: 'window', mode })">{{ name }}</button>
          </div>
          <div class="setting-row">
            <label for="sessionWindowAspect">窗口比例</label>
            <select id="sessionWindowAspect" :value="session.preferences?.windowAspect ?? 'stream'"
              :disabled="controlsDisabled || session.preferences?.windowMode !== 'windowed'" @change="changeWindowAspect">
              <option v-for="(name, aspect) in windowAspects" :key="aspect" :value="aspect">{{ name }}</option>
            </select>
          </div>
          <p v-if="session.preferences?.windowMode !== 'windowed'" class="panel-hint">窗口模式下可调整比例。</p>
        </section>
        <section v-else-if="page === 'sound'" class="settings-page" aria-label="声音设置">
          <div class="setting-row volume-row">
            <label for="sessionVolume">音量</label>
            <input id="sessionVolume" v-model.number="volume" type="range" min="0" max="100" :disabled="controlsDisabled"
              :aria-valuetext="`${volume}%`" @change="changeAudio(!!session.preferences?.muted)" />
            <span>{{ volume }}%</span>
          </div>
          <div class="setting-row">
            <span>本机静音</span>
            <ToggleSwitch label="本机静音" :model-value="!!session.preferences?.muted" :disabled="controlsDisabled"
              @update:model-value="changeAudio" />
          </div>
          <div class="setting-row">
            <span>被控端静音运行</span>
            <ToggleSwitch label="被控端静音运行" :model-value="!session.preferences?.hostAudio"
              :disabled="controlsDisabled || !!hostAudioBlock"
              @update:model-value="enabled => changeAudio(!!session.preferences?.muted, !enabled)" />
          </div>
          <p class="panel-hint">{{ hostAudioBlock || '切换被控端静音会短暂重连。关闭后允许被控端同时播放声音。' }}</p>
        </section>
        <section v-else-if="page === 'peripherals'" class="settings-page" aria-label="外设设置">
          <div class="segments" role="group" aria-label="鼠标模式">
            <button v-for="(name, mode) in mouseModes" :key="mode" type="button"
              :class="{ active: session.preferences?.mouseMode === mode }" :aria-pressed="session.preferences?.mouseMode === mode"
              :disabled="controlsDisabled || session.viewing" @click="apply({ kind: 'mouse', mode })">{{ name }}</button>
          </div>
          <p v-if="session.viewing" class="panel-hint">关闭观看模式后可切换鼠标模式。</p>
        </section>
        <section v-else-if="page === 'security'" class="settings-page privacy-page" aria-label="隐私屏设置">
          <div class="privacy-heading">
            <strong>隐私屏</strong>
            <span class="privacy-status" :class="{ live: privacyEnabled && !privacy?.pending && privacy?.videoState !== 'stalled' }" role="status">{{ privacyStatus }}</span>
            <ToggleSwitch label="隐私屏" :model-value="privacyEnabled" :disabled="controlsDisabled || privacy?.pending"
              @update:model-value="setPrivacyEnabled" />
          </div>
          <div class="privacy-modes" role="group" aria-label="隐私屏模式">
            <button type="button" :aria-pressed="privacyMode === 'wallpaper'" :disabled="privacy?.pending || virtualOff"
              :title="virtualOff ? '先开启显示器，再切换壁纸' : undefined" @click="privacyMode = 'wallpaper'">
              <ImageIcon :size="16" />显示壁纸
            </button>
            <button type="button" :aria-pressed="privacyMode === 'off'" :disabled="privacy?.pending" @click="privacyMode = 'off'">
              <MonitorOff :size="16" />关闭屏幕
            </button>
          </div>
          <template v-if="privacyMode === 'wallpaper'">
            <img class="privacy-preview" :src="wallpaperUrl(privacyWallpaper)" alt="所选壁纸预览" draggable="false">
            <div class="wallpaper-grid" role="group" aria-label="选择内置壁纸"
              @keydown.left.prevent="stepWallpaper(-1, true)" @keydown.right.prevent="stepWallpaper(1, true)">
              <button v-for="number in 13" :key="number" type="button" class="wallpaper-choice"
                :aria-label="'壁纸 ' + number" :title="'壁纸 ' + number" :aria-pressed="privacyWallpaper === number"
                :tabindex="privacyWallpaper === number ? 0 : -1" @click="privacyWallpaper = number">
                <img :src="wallpaperUrl(number)" alt="" draggable="false" />
                <Check v-if="privacyWallpaper === number" :size="13" :stroke-width="3" aria-hidden="true" />
              </button>
              <button type="button" aria-label="上一张壁纸" title="上一张壁纸" @click="stepWallpaper(-1)"><ChevronLeft :size="17" /></button>
              <button type="button" aria-label="下一张壁纸" title="下一张壁纸" @click="stepWallpaper(1)"><ChevronRight :size="17" /></button>
            </div>
          </template>
          <div v-else-if="session.stage === 'reconnecting'" class="privacy-standby" role="status">
            <RefreshCw :size="32" />
            <strong>正在重连画面</strong>
            <span>正在退出本次远控并重新连接，请暂停键鼠操作。</span>
          </div>
          <div v-else-if="virtualStandby && physicalReturn" class="privacy-standby privacy-virtual">
            <Monitor :size="32" :stroke-width="1.5" />
            <strong>已切回实体屏</strong>
            <span>{{ reconnectBlock || '画面卡住时可退出本次远控并重新连接。画面和声音会中断。' }}</span>
            <button type="button" class="secondary privacy-reconnect"
              :disabled="controlsDisabled || privacy?.pending || !!reconnectBlock" @click="reconnectVideo">
              <RefreshCw :size="15" />重连画面
            </button>
            <button type="button" class="primary privacy-apply" :disabled="controlsDisabled || privacy?.pending"
              @click="setPrivacyEnabled(true)">关闭显示器</button>
          </div>
          <div v-else-if="virtualStandby" class="privacy-standby privacy-virtual">
            <MonitorOff :size="32" :stroke-width="1.5" />
            <strong>{{ virtualOff ? '实体屏已停止输出' : privacy?.virtualActive ? '当前使用虚拟屏' : '切换到虚拟屏' }}</strong>
            <span v-if="virtualOff && privacy?.refreshAvailable">画面或鼠标卡住时，可刷新画面。刷新不会主动点亮实体屏。</span>
            <span v-else-if="virtualOff">正在使用虚拟屏。若画面卡住，请点「开启显示器」。</span>
            <span v-else-if="privacy?.virtualActive">开启显示器后会尝试切回实体屏。若实体屏未就绪，继续使用虚拟屏。</span>
            <span v-else>被控端已开启虚拟显示器。关屏后实体屏将失去视频信号，远控改用虚拟屏。</span>
            <button v-if="virtualOff && privacy?.refreshAvailable" type="button" class="secondary privacy-refresh"
              :disabled="controlsDisabled || privacy.pending"
              @click="apply({ kind: 'privacyScreen', mode: 'refresh', wallpaper: privacyWallpaper })">
              <RefreshCw :size="15" />刷新画面
            </button>
            <button v-if="canWake" type="button"
              class="primary privacy-wake" :disabled="controlsDisabled || privacy?.pending"
              @click="apply({ kind: 'privacyScreen', mode: 'wake', wallpaper: privacyWallpaper })">
              <Monitor :size="15" />{{ privacy?.physicalPending ? '重试开启显示器' : '开启显示器' }}
            </button>
            <button v-if="!virtualOff" type="button" class="privacy-apply" :class="canWake ? 'secondary' : 'primary'"
              :disabled="controlsDisabled || privacy?.pending"
              @click="setPrivacyEnabled(true)">{{ canWake ? '保持关屏并保护键鼠' : '关闭显示器' }}</button>
          </div>
          <div v-else class="privacy-standby">
            <MonitorOff :size="34" :stroke-width="1.5" />
            <strong>开关显示器需先启用虚拟屏</strong>
            <span>请在被控电脑停止接受控制，前往「设置 → 电源与屏幕」开启「虚拟显示器」，再重新接受控制。</span>
            <span v-if="privacy?.available">当前隐私屏开关仅尝试 DDC/CI 待机，部分显示器不支持。若已启用虚拟屏，请更新两端程序。</span>
          </div>
          <div v-if="session.stage !== 'reconnecting' && (privacy?.error || (!privacy?.available && native))" class="privacy-message" role="status">
            <span>{{ privacy?.error || '正在连接隐私屏…' }}</span>
            <button v-if="!privacy?.available && privacy?.error" type="button" aria-label="重连隐私屏" title="重连隐私屏"
              :disabled="controlsDisabled || privacy.pending" @click="apply({ kind: 'privacyScreen', mode: 'retry', wallpaper: privacyWallpaper })">
              <RefreshCw :size="16" />
            </button>
          </div>
          <button v-else-if="privacyEnabled && privacyChanged && !virtualStandby" type="button" class="primary privacy-apply"
            :disabled="controlsDisabled || privacy?.pending" @click="setPrivacyEnabled(true)">应用更改</button>
          <div v-else-if="virtualStandby" class="privacy-caption">
            <span>本机紧急解除</span><span>Ctrl+Alt+Shift+F12</span>
          </div>
          <div v-else class="privacy-caption">
            <span>{{ privacyMode === 'wallpaper' ? '内置壁纸' : '显示器电源' }}</span>
            <span v-if="privacyMode === 'wallpaper'" aria-live="polite">{{ privacyWallpaper }} / 13</span>
            <span v-else>{{ privacy?.mode === 'off' ? '已待机' : '未待机' }}</span>
          </div>
        </section>
        <section v-else-if="page === 'tools'" class="settings-page tools-page" aria-label="远控工具">
          <div class="setting-row">
            <span>性能监测</span>
            <ToggleSwitch label="性能监测" :model-value="performanceEnabled" :disabled="controlsDisabled || savingPerformance"
              @update:model-value="setPerformanceEnabled" />
          </div>
          <div class="setting-row">
            <span>观看模式</span>
            <ToggleSwitch label="观看模式" :model-value="session.viewing" :disabled="controlsDisabled"
              @update:model-value="enabled => apply({ kind: 'viewing', enabled })" />
          </div>
          <button type="button" class="menu-row annotation-entry" :aria-expanded="session.annotation.toolbarOpen"
            :disabled="controlsDisabled || !session.viewing" :title="session.viewing ? undefined : '开启观看模式后可用'"
            @click="openAnnotationToolbar">
            <Pencil class="row-icon" :size="17" aria-hidden="true" />标注
            <ChevronRight class="row-arrow" :size="15" aria-hidden="true" />
          </button>
          <p class="panel-hint">{{ session.viewing ? '仅观看实时画面，无法操作对方电脑。' : '开启观看模式后可使用标注，关闭时清空笔迹。' }}</p>
        </section>
      </div>
    </section>
  </div>
</template>

<style scoped>
.session-ball {
  inset: 0;
  width: 100%;
  height: 100%;
  padding: 0;
  overflow: hidden;
  border: 0;
  border-radius: 0;
  background: transparent;
  box-shadow: none;
}
.session-ball::before {
  content: '';
  position: absolute;
  inset: 0;
  border: 1px solid #ffffff75;
  border-radius: 50%;
  background: #ffffff73;
  transition: background 160ms ease;
}
.session-ball:hover::before, .session-ball:focus-visible::before { background: #ffffffb3; }
.session-ball img { position: relative; pointer-events: none; }
.session-ball[data-edge='left']::before { left: -100%; }
.session-ball[data-edge='right']::before { right: -100%; }
.session-ball[data-edge='top']::before { top: -100%; }
.session-ball[data-edge='bottom']::before { bottom: -100%; }
.settings-panel {
  position: absolute;
  inset: 3px;
  display: flex;
  flex-direction: column;
  padding: 6px;
  overflow: hidden;
  border: 1px solid var(--line);
  border-radius: 12px;
  background: var(--surface);
  box-shadow: 0 2px 8px #14294140;
  color: var(--ink);
  font-size: var(--body);
}
.panel-header {
  display: flex;
  align-items: center;
  gap: 6px;
  flex-shrink: 0;
  min-height: 36px;
  padding: 0 5px;
  margin-bottom: 4px;
  border-bottom: 1px solid var(--divider);
}
.panel-header h2 {
  flex: 1;
  min-width: 0;
  margin: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  font-size: var(--body);
  font-weight: 600;
}
.header-button {
  display: grid;
  flex-shrink: 0;
  place-items: center;
  width: 27px;
  height: 27px;
  padding: 0;
  border-radius: 6px;
  color: var(--text);
}
.panel-body { min-height: 0; scroll-padding-block: 4px; overflow: auto; scrollbar-width: none; }
.panel-body :deep(.inline-message) { position: sticky; top: 0; z-index: 1; max-height: 110px; overflow: auto; margin: 4px 5px; padding: 6px 8px; font-size: var(--caption); }
.menu-list { display: grid; gap: 2px; }
.menu-list .menu-row { min-height: clamp(30px, calc((100vh - 90px) / 10), 39px); }
.menu-row {
  display: flex;
  align-items: center;
  gap: 11px;
  width: 100%;
  min-height: 39px;
  padding: 0 10px;
  border-radius: 7px;
  color: inherit;
  font-size: var(--body);
  text-align: left;
}
.menu-row:hover:enabled, .header-button:hover { background: var(--hover); }
.menu-row:focus-visible, .header-button:focus-visible { outline: 2px solid var(--focus); outline-offset: -2px; }
.row-icon, .row-arrow { flex-shrink: 0; }
.row-arrow { margin-left: auto; color: var(--quiet); }
.menu-row:disabled { color: var(--disabled); }
.menu-row:enabled:hover { color: var(--accent); }
.exit-group { display: grid; gap: 2px; margin-top: 3px; padding-top: 4px; border-top: 1px solid var(--divider); }
.exit-row { color: var(--danger); }
.exit-row:hover:enabled { color: var(--danger-hover); background: var(--danger-soft); }
.settings-page { padding: 5px 9px 10px; }
.settings-page h3 { margin: 7px 0; font-size: var(--small); font-weight: 600; }
.segments { display: flex; gap: 3px; padding: 3px; border-radius: var(--radius); background: var(--hover); }
.segments button { flex: 1; min-height: 33px; color: var(--muted); font-size: var(--small); border-radius: var(--radius-sm); }
.segments button:enabled:hover { background: var(--pressed); color: var(--ink); }
.segments button.active { background: var(--surface); color: var(--accent); font-weight: var(--strong); }
.segments button:disabled { color: var(--disabled); }
.session-details dl { margin: 4px 0; }
.session-details dl div {
  display: flex; align-items: center; justify-content: space-between; gap: 10px;
  border-bottom: 1px solid var(--divider); padding: 10px 0; font-size: var(--small);
}
.session-details dt { flex: none; color: var(--muted); }
.session-details dd {
  display: -webkit-box; -webkit-line-clamp: 2; -webkit-box-orient: vertical; overflow: hidden;
  text-align: right; margin: 0; overflow-wrap: anywhere; font-variant-numeric: tabular-nums;
}
.setting-row {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 9px;
  min-height: 45px;
  padding-block: 7px;
  font-size: var(--small);
}
.setting-row select { width: 116px; min-width: 0; height: 31px; font-size: var(--caption); }
.volume-row input { flex: 1; min-width: 0; margin: 0; }
.volume-row span { min-width: 3em; text-align: right; font-variant-numeric: tabular-nums; }
.panel-hint { margin: 8px 0; color: var(--muted); font-size: var(--caption); line-height: 1.55; }
.apply-quality { width: 100%; min-height: 35px; margin-top: 4px; padding: 5px 8px; }
.annotation-entry { margin-top: 5px; }
.annotation-entry:disabled { color: var(--muted); }
.privacy-page { display: grid; gap: 8px; padding: 3px 7px 5px; }
.privacy-heading, .privacy-caption, .privacy-message { display: flex; align-items: center; gap: 9px; }
.privacy-heading { min-height: 29px; }
.privacy-heading strong { font-size: 15px; }
.privacy-status, .privacy-caption { color: var(--muted); font-size: var(--caption); }
.privacy-status { margin-left: auto; }
.privacy-status.live { color: var(--positive); }
.privacy-caption { justify-content: space-between; font-variant-numeric: tabular-nums; min-height: 25px; }
.privacy-modes { display: grid; grid-template-columns: 1fr 1fr; padding: 3px; gap: 3px; background: var(--hover); border-radius: 8px; }
.privacy-modes button, .wallpaper-grid button, .privacy-message button {
  display: flex; align-items: center; justify-content: center; gap: 6px; border-radius: 5px;
  padding: 0; min-width: 0; color: var(--text); font-size: var(--small);
}
.privacy-modes button { height: 30px; }
.privacy-modes button[aria-pressed=true] { color: var(--accent); background: white; box-shadow: 0 1px 4px #26436324; font-weight: 600; }
.privacy-preview { width: 100%; aspect-ratio: 16 / 9; object-fit: contain; background: var(--hover); border-radius: 7px; display: block; }
.wallpaper-grid { display: grid; grid-template-columns: repeat(5, minmax(0, 1fr)); gap: 6px; }
.wallpaper-grid button { aspect-ratio: 16 / 9; position: relative; background: var(--hover); border: 0; }
.wallpaper-grid img { width: 100%; height: 100%; object-fit: contain; border-radius: 4px; }
.wallpaper-choice[aria-pressed=true] { outline: 2px solid var(--accent); outline-offset: 1px; }
.wallpaper-choice svg { position: absolute; right: 1px; bottom: 1px; color: white; background: var(--accent); border-radius: 50%; padding: 1px; }
.wallpaper-grid button:hover, .privacy-modes button:enabled:hover { box-shadow: 0 0 0 2px var(--accent-border); }
.privacy-modes button:disabled { color: var(--quiet); }
.privacy-page button:focus-visible { outline: 2px solid var(--accent-pressed); outline-offset: 1px; }
.privacy-standby { min-height: 242px; display: grid; justify-items: center; align-content: center; gap: 10px; color: var(--muted); }
.privacy-standby span { max-width: 225px; font-size: var(--caption); line-height: 1.6; text-align: center; }
.privacy-virtual { min-height: 214px; gap: 8px; padding: 10px; border-radius: 9px; background: var(--subtle); }
.privacy-virtual strong { color: var(--text); }
.privacy-virtual button { width: 100%; min-height: 32px; font-size: var(--small); }
.privacy-message { color: var(--warning); line-height: 1.45; font-size: var(--caption); overflow-wrap: anywhere; }
.privacy-message button { flex: none; width: 30px; height: 30px; background: var(--hover); color: var(--accent); }
.privacy-apply { min-height: 32px; font-size: var(--small); padding: 4px; }
</style>
