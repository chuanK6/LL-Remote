<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref } from 'vue'
import { invoke } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import { getCurrentWindow } from '@tauri-apps/api/window'
import { ChevronLeft, ChevronRight, LayoutGrid, LogOut, Mouse, PanelTop, Pencil, SlidersHorizontal, Volume2, Wrench, X } from 'lucide-vue-next'
import { bridge, native } from '../bridge'
import { normalizeError } from '../domain'
import { defaultStream, emptySession, type SessionPatch, type SessionSnapshot, type WindowAspect, type WindowMode, type MouseMode } from '../types'
import FeedbackMessage from '../components/FeedbackMessage.vue'
import StreamQuality from '../components/StreamQuality.vue'
import ToggleSwitch from '../components/ToggleSwitch.vue'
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
  { id: 'more', label: '更多', icon: LayoutGrid },
] as const
type Page = typeof menu[number]
const page = ref<Page['id'] | null>(null)
const menuButtons = ref<HTMLElement>()
const backButton = ref<HTMLButtonElement>()
const pageTitle = computed(() => menu.find(item => item.id === page.value)?.label)
const windowModes: Record<WindowMode, string> = { windowed: '窗口', fullscreen: '全屏', borderless: '无边框' }
const windowAspects: Record<WindowAspect, string> = { stream: '跟随串流', '16:9': '16:9', '16:10': '16:10', '4:3': '4:3', '21:9': '21:9' }
const mouseModes: Record<MouseMode, string> = { office: '办公鼠标', game: '游戏鼠标' }
type Edge = 'left' | 'right' | 'top' | 'bottom'
const dockedEdge = ref<Edge>('right')
const dragging = ref(false)
const applying = ref(false)
const layingOut = ref(false)
const disconnecting = ref(false)
const performanceEnabled = ref(false)
const savingPerformance = ref(false)
const error = ref('')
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
function openPage(next: Page['id']) {
  const preferences = session.value.preferences
  if (next === 'quality' && preferences) qualityDraft.value = { ...preferences }
  if (next === 'sound' && preferences) volume.value = preferences.volume
  error.value = ''
  page.value = next
  void nextTick(() => backButton.value?.focus())
}
function showMenu() {
  const previous = page.value
  page.value = null
  error.value = ''
  void nextTick(() => menuButtons.value?.querySelector<HTMLElement>(`[data-page="${previous}"]`)?.focus())
}
function escape() {
  if (page.value) showMenu()
  else void layout(false)
}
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
function applyQuality() {
  if (!qualityChanged.value) return
  const { width, height, fps, bitrateKbps } = qualityDraft.value
  return apply({ kind: 'quality', width, height, fps, bitrateKbps })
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
async function changeAudio(muted: boolean) {
  const preferences = session.value.preferences
  if (!preferences) return
  await apply({ kind: 'audio', volume: volume.value, muted, device: preferences.audioDevice, hostAudio: preferences.hostAudio })
  volume.value = session.value.preferences?.volume ?? preferences.volume
}
onMounted(async () => {
  document.documentElement.classList.add('session-window')
  if (!native) return
  session.value = await bridge.session()
  stopListening = await bridge.listenSession(value => { session.value = value })
  stopFocusListener = await getCurrentWindow().onFocusChanged(({ payload: focused }) => {
    if (!focused) void layout(false)
  })
  stopDismissListener = await listen('ll:session-controls-dismiss', () => { void layout(false) })
  polling = setInterval(async () => {
    if (!applying.value && !disconnecting.value) session.value = await bridge.session().catch(() => session.value)
  }, 1000)
})
onBeforeUnmount(() => { clearInterval(polling); stopListening?.(); stopFocusListener?.(); stopDismissListener?.() })
</script>
<template>
  <div class="session-surface" @pointerdown.self="layout(false)" @keydown.esc.prevent="escape">
    <button v-if="!expanded" class="session-ball" :data-edge="dragging ? undefined : dockedEdge" aria-label="打开会话悬浮球设置"
      :title="error || '会话设置'" :disabled="layingOut"
      @click="openPanel" @pointerdown="startDrag" @pointermove="drag"
      @pointerup="finishDrag" @pointercancel="finishDrag" @lostpointercapture="finishDrag"><span>LL</span></button>
    <section v-else class="settings-panel" aria-label="本次远控设置">
      <header class="panel-header">
        <button v-if="page" ref="backButton" class="header-button" aria-label="返回菜单" @click="showMenu"><ChevronLeft :size="18" /></button>
        <h2 :title="pageTitle || session.deviceName || undefined">{{ pageTitle || session.deviceName || '远控设置' }}</h2>
        <button class="header-button" aria-label="收起悬浮面板" @click="layout(false)"><X :size="16" /></button>
      </header>
      <div class="panel-body">
        <FeedbackMessage :message="error" kind="error" />
        <nav v-if="!page" ref="menuButtons" class="menu-list" aria-label="远控设置菜单">
          <button v-for="item in menu" :key="item.id" type="button" class="menu-row" :data-page="item.id"
            :disabled="item.id === 'quality' && !session.preferences" @click="openPage(item.id)">
            <component :is="item.icon" class="row-icon" :size="17" aria-hidden="true" />
            <span>{{ item.label }}</span>
            <ChevronRight class="row-arrow" :size="15" aria-hidden="true" />
          </button>
          <div class="exit-group">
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
            <span>静音</span>
            <ToggleSwitch label="静音" :model-value="!!session.preferences?.muted" :disabled="controlsDisabled"
              @update:model-value="changeAudio" />
          </div>
        </section>
        <section v-else-if="page === 'peripherals'" class="settings-page" aria-label="外设设置">
          <div class="segments" role="group" aria-label="鼠标模式">
            <button v-for="(name, mode) in mouseModes" :key="mode" type="button"
              :class="{ active: session.preferences?.mouseMode === mode }" :aria-pressed="session.preferences?.mouseMode === mode"
              :disabled="controlsDisabled || session.viewing" @click="apply({ kind: 'mouse', mode })">{{ name }}</button>
          </div>
          <p v-if="session.viewing" class="panel-hint">关闭观看模式后可切换鼠标模式。</p>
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
  color: #292929cf;
  background: transparent;
  box-shadow: none;
  font-size: 9px;
  letter-spacing: -.8px;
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
.session-ball span { position: relative; }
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
  border: 1px solid #f5faffb8;
  border-radius: 12px;
  background: #f3f7fce8;
  box-shadow: 0 2px 8px #14294140;
  color: #203147;
  font-size: 14px;
}
.panel-header {
  display: flex;
  align-items: center;
  gap: 6px;
  flex-shrink: 0;
  min-height: 34px;
  padding: 0 5px;
  margin-bottom: 4px;
  border-bottom: 1px solid #839ab32b;
}
.panel-header h2 {
  flex: 1;
  min-width: 0;
  margin: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  font-size: 14px;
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
  color: #42546c;
}
.panel-body { min-height: 0; overflow: auto; scrollbar-width: thin; }
.panel-body :deep(.inline-message) { margin: 4px 5px; padding: 6px 8px; font-size: 12px; }
.menu-list { display: grid; gap: 2px; }
.menu-row {
  display: flex;
  align-items: center;
  gap: 11px;
  width: 100%;
  min-height: 38px;
  padding: 0 10px;
  border-radius: 7px;
  color: inherit;
  font-size: 14px;
  text-align: left;
}
.menu-row:hover:enabled, .header-button:hover { background: #bfd2e54f; }
.menu-row:focus-visible, .header-button:focus-visible { outline: 2px solid var(--blue); outline-offset: -2px; }
.row-icon, .row-arrow { flex-shrink: 0; }
.row-arrow { margin-left: auto; color: #54667f; }
.exit-group { margin-top: 3px; padding-top: 4px; border-top: 1px solid #839ab32b; }
.exit-row { color: #b23836; }
.exit-row:hover:enabled { background: #efb6b24d; }
.settings-page { padding: 5px 9px 10px; }
.settings-page h3 { margin: 7px 0; font-size: 13px; font-weight: 600; }
.settings-page .segments button { min-height: 33px; }
.setting-row {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 9px;
  min-height: 45px;
  border-bottom: 1px solid #839ab32b;
  font-size: 13px;
}
.setting-row select { width: 116px; min-width: 0; height: 31px; font-size: 12px; }
.volume-row input { flex: 1; min-width: 0; margin: 0; }
.volume-row span { min-width: 3em; text-align: right; font-variant-numeric: tabular-nums; }
.panel-hint { margin: 8px 0; color: #5b6d84; font-size: 12px; line-height: 1.55; }
.apply-quality { width: 100%; min-height: 35px; margin-top: 4px; padding: 5px 8px; }
.annotation-entry { margin-top: 5px; }
.annotation-entry:disabled { color: #69798d; }
</style>
