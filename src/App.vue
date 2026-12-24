<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { getCurrentWindow } from '@tauri-apps/api/window'
import { UserRound, CalendarCheck, CircleArrowUp, Menu, Monitor, MonitorUp, X, ArrowRight, KeyRound } from 'lucide-vue-next'
import { bridge, native } from './bridge'
import { normalizeError } from './domain'
import { formatShortcut, readShortcut, shortcutActions } from './shortcuts'
import { useAppStore } from './stores/app'
import ConnectionBanner from './components/ConnectionBanner.vue'
import SelectValue from './components/SelectValue'
import FeedbackMessage from './components/FeedbackMessage.vue'
import SessionPanel from './pages/SessionPanel.vue'
import SessionAnnotationToolbar from './pages/SessionAnnotationToolbar.vue'
import MainSidebar from './components/MainSidebar.vue'
import IncomingControlPanel from './components/IncomingControlPanel.vue'
import HostIdentityDialog from './components/HostIdentityDialog.vue'
import RoleSwitchDialog from './components/RoleSwitchDialog.vue'
import type { UnlistenFn } from '@tauri-apps/api/event'
import type { IncomingControl } from './types'
const app = useAppStore()
const route = useRoute()
const router = useRouter()
const windowLabel = native ? getCurrentWindow().label : ''
const annotationWindow = windowLabel === 'session-annotation'
const overlay = annotationWindow || windowLabel === 'session-controls' || new URLSearchParams(location.search).get('window') === 'session'
const smallWindow = window.matchMedia?.('(max-width: 780px)')
const compact = ref(smallWindow?.matches ?? false)
const drawer = ref<HTMLDialogElement>()
const drawerOpen = ref(false)
function closeDrawer() { if (drawer.value?.open) drawer.value.close() }
function resizeShell() {
  compact.value = smallWindow?.matches ?? false
  if (!compact.value) closeDrawer()
}
function showDrawer() {
  drawer.value?.showModal()
  drawerOpen.value = true
}
const latestVersion = ref<string | null>(null)
const pairingDialog = ref<HTMLDialogElement>()
const pairingInput = ref<HTMLInputElement>()
const incomingPairingId = ref('')
const incomingPin = ref('')
const incomingName = ref('roth')
const pairingError = ref('')
const pendingPairings = computed(() => app.snapshot.sunshine.pendingPairings)
const incomingPairing = computed(() => pendingPairings.value.find(pairing => pairing.id === incomingPairingId.value))
let seenPairings = new Set<string>()
let refreshTimer: ReturnType<typeof setInterval> | undefined
let stopFocusListener: UnlistenFn | undefined
let stopIncomingListener: UnlistenFn | undefined
let stopSigninListener: UnlistenFn | undefined
const incomingControl = ref<IncomingControl | null>(null)
const incomingExpanded = ref(false)
watch(incomingExpanded, async expanded => {
  closeDrawer()
  await nextTick()
  if (document.querySelector('dialog[open]')) return
  if (expanded) document.querySelector<HTMLElement>('.controlled-page')?.focus({ preventScroll: true })
  else if (incomingControl.value) document.querySelector<HTMLElement>('.controlled-card, .controlled-link')?.focus({ preventScroll: true })
})
function visit(path: string) {
  incomingExpanded.value = false
  void router.push(path)
}
const routeDeviceId = computed(() => route.name === 'history-device'
  ? app.snapshot.history.find(entry => entry.id === route.params.id)?.deviceId
  : ['device', 'saved-history-device', 'favorite-device'].includes(String(route.name)) ? route.params.id : null)
const deviceHasStream = computed(() => routeDeviceId.value === app.snapshot.session.deviceId && !!routeDeviceId.value && app.snapshot.session.stage === 'streaming')

async function openReleasePage() {
  try {
    await bridge.openReleasePage()
  } catch (caught) {
    app.tell(normalizeError(caught).message)
  }
}

function handleShortcut(event: KeyboardEvent) {
  if (event.defaultPrevented || (event.target instanceof HTMLElement && event.target.closest('input, textarea, select, [contenteditable], dialog[open]'))) return
  const shortcut = readShortcut(event)
  if (!shortcut) return
  const binding = formatShortcut(shortcut)
  const action = shortcutActions.find(candidate => formatShortcut(app.snapshot.preferences.shortcuts[candidate]) === binding)
  if (!action) return
  event.preventDefault()
  if (event.repeat || app.loading) return
  void bridge.triggerShortcut(action).catch(caught => { app.error = normalizeError(caught) })
}

function updateIncomingControl(control: IncomingControl) {
  if (control.count === 0) {
    incomingControl.value = null
    incomingExpanded.value = false
    return
  }
  if (control.startedAt !== incomingControl.value?.startedAt || control.count > (incomingControl.value?.count ?? 0)) {
    incomingExpanded.value = true
  }
  incomingControl.value = control
  app.firstConnectionObserved = true
}

async function showPairingDialog() {
  await nextTick()
  if (overlay || !incomingPairing.value || !pairingDialog.value || pairingDialog.value.open) return
  closeDrawer()
  pairingDialog.value.showModal()
  pairingInput.value?.focus()
}
function closePairingDialog() {
  if (app.loading) return
  pairingDialog.value?.close()
}
function clearPairingInput() {
  incomingPin.value = ''
  incomingName.value = 'roth'
  pairingError.value = ''
}
async function confirmIncomingPin() {
  if (!/^\d{4}$/.test(incomingPin.value)) {
    pairingInput.value?.focus()
    pairingError.value = '请输入控制端显示的四位数字 PIN。'
    return
  }
  if (!incomingName.value.trim()) {
    document.getElementById('incomingPairingName')?.focus()
    pairingError.value = '请输入配对设备名称。'
    return
  }
  const selectedId = incomingPairingId.value
  if (!selectedId || !incomingPairing.value) return
  pairingError.value = ''
  const result = await app.run(() => bridge.sunshinePair(incomingPin.value, incomingName.value.trim(), selectedId))
  if (!result) {
    pairingError.value = app.error?.message || ''
    if (app.error?.code === 'PAIRING_FAILED') incomingPin.value = ''
    return
  }
  pairingDialog.value?.close()
  clearPairingInput()
  app.apply(result)
  app.tell('配对已确认，控制端将自动连接桌面。')
}
async function verifySunshine() {
  closePairingDialog()
  await router.push('/setup')
}
// A request may arrive while bootstrap still disables the form.
watch(() => app.loading, busy => {
  const dialog = pairingDialog.value
  if (!busy && dialog?.open && (document.activeElement === dialog || document.activeElement === document.body)) {
    pairingInput.value?.focus()
  }
}, { flush: 'post' })
watch(incomingPairingId, clearPairingInput)
watch(pendingPairings, pairings => {
  if (overlay) return
  const newPairing = pairings.find(pairing => !seenPairings.has(pairing.id))
  seenPairings = new Set(pairings.map(pairing => pairing.id))
  if (!pairings.length) {
    pairingDialog.value?.close()
    incomingPairingId.value = ''
    clearPairingInput()
    return
  }
  if (!pairings.some(pairing => pairing.id === incomingPairingId.value)) incomingPairingId.value = pairings[0].id
  if (newPairing && !pairingDialog.value?.open) {
    incomingPairingId.value = newPairing.id
    void showPairingDialog()
  }
}, { deep: true, immediate: true, flush: 'post' })
onMounted(async () => {
  if (overlay) return
  if (native) {
    void bridge.checkForUpdate().then(version => { latestVersion.value = version }).catch(() => {})
  }
  smallWindow?.addEventListener('change', resizeShell)
  await app.init()
  if (!native && route.name === 'devices' && app.snapshot.devices[0]) await router.replace(`/device/${app.snapshot.devices[0].id}`)
  if (native) {
    globalThis.addEventListener('keydown', handleShortcut)
    const window = getCurrentWindow()
    stopSigninListener = await bridge.listenSigninUpdated(() => { void app.refreshSigninStatus() })
    let receivedUpdate = false
    stopIncomingListener = await bridge.listenIncomingControl(control => {
      receivedUpdate = true
      updateIncomingControl(control)
    })
    void bridge.incomingControl().then(control => {
      if (!receivedUpdate) updateIncomingControl(control)
    }).catch(caught => { app.error = normalizeError(caught) })
    stopFocusListener = await window.onFocusChanged(event => {
      if (event.payload && app.initialized) {
        void app.refreshBackground()
        app.updateSigninClock()
      }
    })
    refreshTimer = setInterval(() => {
      if (app.initialized) {
        void app.refreshBackground()
        app.updateSigninClock()
      }
    }, 4000)
  }
})
onBeforeUnmount(() => smallWindow?.removeEventListener('change', resizeShell))
onBeforeUnmount(() => { globalThis.removeEventListener('keydown', handleShortcut); clearInterval(refreshTimer); stopFocusListener?.(); stopIncomingListener?.(); stopSigninListener?.(); clearPairingInput() })
watch(() => app.signinAccount, account => {
  if (native && !overlay && account) void app.refreshSigninStatus()
}, { immediate: true })
watch(() => app.snapshot.session.stage, stage => {
  if (overlay) return
  if (stage === 'pairing') router.push('/pairing')
})
// Wait for the snapshot that contains the committed profile. The stream event
// can arrive first, and saving a new record can evict the open history row.
watch(() => [app.snapshot.session, app.snapshot.devices, app.snapshot.history] as const, ([session, devices, history], previous) => {
  const id = session.deviceId
  if (overlay || session.stage !== 'streaming' || !id || !devices.some(device => device.id === id)) return
  const requested = session.requestedDeviceId
  const fromRecord = route.name === 'history-device' && requested &&
    previous?.[2].some(entry => entry.id === route.params.id && entry.deviceId === requested)
  const fromDevice = requested && route.params.id === requested &&
    ['device', 'saved-history-device', 'favorite-device'].includes(String(route.name))
  if (route.name === 'pairing' || (fromDevice && requested !== id) ||
      (fromRecord && !history.some(entry => entry.id === route.params.id && entry.deviceId === id))) {
    app.selectedDeviceId = id
    void router.replace({ name: 'device', params: { id } })
  }
})
watch(() => route.fullPath, () => {
  closeDrawer()
  app.error = null
  document.querySelector('.workspace')?.scrollTo?.({ top: 0 })
  const id = routeDeviceId.value || route.params.id
  if (typeof id === 'string' && app.snapshot.devices.some(device => device.id === id)) app.selectedDeviceId = id
})
</script>
<template>
  <SessionAnnotationToolbar v-if="annotationWindow" />
  <SessionPanel v-else-if="overlay" />
  <div v-else class="shell" :class="{ 'incoming-expanded': incomingExpanded }">
    <header class="topbar">
      <button v-if="compact && !incomingExpanded" aria-label="打开导航" class="plain-icon"
        aria-controls="navDrawer" :aria-expanded="drawerOpen" @click="showDrawer"><Menu :size="20" /></button>
      <button v-if="compact && incomingControl && !incomingExpanded" type="button" class="tiny-button controlled-link"
        aria-label="展开本机被控状态" @click="incomingExpanded = true">
        <MonitorUp :size="16" />本机被控中
      </button>
      <div v-else class="local-context">
        <template v-if="native">
          <Monitor :size="16" aria-hidden="true" />
          <span class="truncate" :title="app.snapshot.account.localName || undefined">{{ app.snapshot.account.localName || '本机' }}</span>
        </template>
        <span v-else class="preview-note truncate" title="界面预览 · 未连接 Windows 内核">界面预览<span> · 未连接 Windows 内核</span></span>
      </div>
      <div class="top-actions">
        <button v-if="app.initialized && app.needsOnboarding" class="tiny-button onboarding-button" @click="visit(app.onboardingPath)">
          完成首次连接<ArrowRight :size="14" />
        </button>
        <button v-if="latestVersion" class="tiny-button update-button" title="在 GitHub 查看发布说明和下载" @click="openReleasePage">
          <CircleArrowUp :size="16" />升级<span>v{{ latestVersion }}</span>
        </button>
        <button class="account-button" :aria-current="route.name === 'account' ? 'page' : undefined"
          :aria-label="app.snapshot.account.username || '皎月连账号'"
          :title="app.snapshot.account.username || '皎月连账号'" @click="visit('/account')">
          <span class="avatar"><UserRound :size="16" /></span>
          <span class="truncate">{{ app.snapshot.account.username || '皎月连账号' }}</span>
        </button>
        <button class="signin-button" :data-signin="app.signinAvailability" @click="app.openSignin"><CalendarCheck :size="15" />签到</button>
      </div>
    </header>
    <dialog id="navDrawer" ref="drawer" aria-label="主导航" @close="drawerOpen = false" @click.self="closeDrawer" />
    <Teleport :to="drawer" :disabled="!compact || !drawer">
      <MainSidebar :hidden="incomingExpanded" :compact="compact" @close="closeDrawer">
        <IncomingControlPanel v-if="!compact && incomingControl && !incomingExpanded" :control="incomingControl" compact @toggle="incomingExpanded = true" />
      </MainSidebar>
    </Teleport>
    <IncomingControlPanel v-if="incomingControl && incomingExpanded" :control="incomingControl" @toggle="incomingExpanded = false" />
    <main v-show="!incomingExpanded" class="workspace" id="pageContent">
      <div class="workspace-inner">
      <ConnectionBanner v-if="!deviceHasStream && !(route.name === 'pairing' && app.snapshot.session.stage === 'pairing' && app.snapshot.session.pin)" />
      <FeedbackMessage v-if="app.signinReminder" :message="app.signinReminder" kind="warning" />
      <FeedbackMessage v-if="app.error" class="operation-error" :message="app.error.message" kind="error">
        <template #action>
          <button class="plain-icon" type="button" aria-label="关闭错误提示" @click="app.error = null"><X :size="15" /></button>
        </template>
      </FeedbackMessage>
      <FeedbackMessage v-if="app.snapshot.storageWarning" :message="app.snapshot.storageWarning" kind="warning" />
      <div v-if="pendingPairings.length" class="connection-banner" role="status"><span>有设备等待本机确认配对 PIN。</span><button class="small-button" @click="showPairingDialog">确认配对 PIN</button></div>
      <div v-if="app.snapshot.sunshine.running && app.snapshot.sunshine.accountInitialized && !app.snapshot.sunshine.credentialValid" class="connection-banner" role="status"><span>验证 Sunshine 管理账号后，可在本机接收并确认配对 PIN。</span><button class="small-button" @click="verifySunshine">验证 Sunshine 管理账号</button></div>
      <RouterView v-if="app.initialized" v-slot="{ Component }">
        <div :key="route.fullPath" class="page-content">
          <component :is="Component" />
        </div>
      </RouterView>
      <div v-else class="loading-page" role="status"><span class="spinner"/>正在读取本机配置…</div>
      </div>
    </main>
  </div>
  <RoleSwitchDialog v-if="!overlay" />
  <HostIdentityDialog v-if="!overlay" />
  <dialog v-if="!overlay" ref="pairingDialog" class="pairing-dialog app-dialog" aria-labelledby="incomingPairingTitle" @close="clearPairingInput" @cancel="app.loading && $event.preventDefault()">
    <h2 id="incomingPairingTitle" class="panel-title"><KeyRound :size="20" />确认远程连接 PIN</h2>
    <p>确认后对方将进入本机桌面。请核对设备，只为信任的连接输入对方显示的四位 PIN。</p>
    <form @submit.prevent="confirmIncomingPin" novalidate @input="pairingError = ''">
      <label class="form-label" for="incomingPairingDevice">请求连接的设备</label>
      <select id="incomingPairingDevice" v-model="incomingPairingId" :disabled="app.loading">
        <SelectValue />
        <option v-for="pairing in pendingPairings" :key="pairing.id" :value="pairing.id">{{ pairing.name || '新设备' }} · {{ pairing.id.slice(0, 8) }}</option>
      </select>
      <div class="pin-fields">
        <div>
          <label class="form-label" for="incomingPairingPin">控制端显示的四位 PIN</label>
          <input id="incomingPairingPin" ref="pairingInput" v-model="incomingPin" class="text-input" inputmode="numeric" pattern="[0-9]{4}" maxlength="4" required autocomplete="off" :disabled="app.loading" placeholder="四位数字 PIN" />
        </div>
        <div>
          <label class="form-label" for="incomingPairingName">配对设备名称</label>
          <input id="incomingPairingName" v-model="incomingName" class="text-input" maxlength="128" autocomplete="off" required :disabled="app.loading" />
        </div>
      </div>
      <FeedbackMessage v-if="!app.snapshot.sunshine.credentialValid" message="请先验证本机 Sunshine 管理账号，再确认此次配对。" kind="warning" />
      <FeedbackMessage :message="pairingError" kind="error" />
      <div class="page-actions"><button v-if="!app.snapshot.sunshine.credentialValid" type="button" class="secondary" :disabled="app.loading" @click="verifySunshine">验证管理账号</button><button type="button" class="secondary" :disabled="app.loading" @click="closePairingDialog">稍后处理</button><button type="submit" class="primary" :disabled="app.loading || !app.snapshot.sunshine.credentialValid">{{ app.loading ? '正在确认…' : '确认并允许连接' }}</button></div>
    </form>
  </dialog>
  <div v-if="app.notice && !overlay" class="toast visible" role="status">{{ app.notice }}</div>
</template>

<style scoped>
.shell {
  --bar-height: 58px;
  display: grid;
  grid-template-columns: clamp(198px, 20vw, 236px) minmax(0, 1fr);
  grid-template-rows: var(--bar-height) minmax(0, 1fr);
  height: 100%;
}
.shell > .sidebar { grid-area: 1 / 1 / -1 / 2; }
.topbar {
  display: flex;
  align-items: center;
  gap: var(--space-3);
  grid-column: 2;
  grid-row: 1;
  padding-inline: var(--gutter);
  border-bottom: 1px solid var(--line);
  background: var(--surface);
}
.incoming-expanded .topbar { grid-column: 1 / -1; }
.local-context, .top-actions, .account-button { display: flex; gap: 9px; align-items: center; min-width: 0; font-size: var(--small); }
.local-context { color: var(--muted); }
.controlled-link { flex: none; background: var(--accent-soft); }
.controlled-link:hover { background: var(--accent-border); }
.preview-note { font-size: var(--caption); }
.top-actions { margin-left: auto; }
.top-actions > :not(.account-button) { flex: none; }
.onboarding-button { margin-right: 4px; }
.account-button { padding: 4px 8px; border-radius: var(--radius); max-width: min(20vw, 230px); color: var(--text); }
.account-button:hover, .account-button[aria-current] { background: var(--hover); color: var(--ink); }
.avatar { display: grid; place-items: center; flex: none; width: 27px; height: 27px; border-radius: 50%; background: var(--accent-soft); color: var(--accent); }
.workspace {
  grid-area: 2 / 2 / 3 / 3;
  min-width: 0;
  overflow: auto;
  scrollbar-width: none;
  padding: clamp(20px, 3.4vh, 32px) var(--gutter) 32px;
  scroll-padding-block: 16px 24px;
}
.workspace-inner { max-width: 1080px; margin-inline: auto; container: content / inline-size; }
#navDrawer {
  margin: 0; padding: 0; width: min(76vw, 250px); max-height: 100%; height: 100%;
  border: none; color: var(--ink); box-shadow: var(--shadow-dialog);
}
#navDrawer::backdrop { background: var(--scrim); }
.loading-page { display: flex; justify-content: center; align-items: center; gap: 10px; min-height: 48vh; color: var(--muted); }
.operation-error { position: sticky; top: 0; max-height: 38vh; overflow: auto; z-index: 4; }
.operation-error button { margin-block: -6px; color: var(--danger); }
.pin-fields { display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); gap: var(--space-3); }
@media (max-height: 500px) {
  .pairing-dialog { width: min(520px, calc(100vw - 32px)); }
  .pairing-dialog .form-label { margin-block: 9px 5px; }
}
#incomingPairingPin { font: 19px var(--mono); letter-spacing: .28em; }
#incomingPairingPin::placeholder { font: var(--body) var(--font); letter-spacing: 0; }
.toast {
  position: fixed; bottom: 24px; left: 50%; transform: translateX(-50%); z-index: 10;
  padding: 11px 18px; max-width: min(90vw, 600px); overflow-wrap: anywhere;
  pointer-events: none; background: var(--ink); color: white; font-size: var(--small);
  border-radius: var(--radius); box-shadow: var(--shadow-popup);
}
@media (max-width: 960px) {
  .preview-note span, .update-button span { display: none; }
  .top-actions { gap: 4px; }
}
@media (max-width: 780px) {
  .shell { grid-template-columns: minmax(0, 1fr); }
  .workspace, .topbar { grid-column: 1; }
  .topbar { gap: 6px; }
}
@media (max-width: 560px) {
  .local-context, .account-button .truncate, .signin-button svg, .onboarding-button svg { display: none; }
  .account-button { padding-inline: 4px; }
}
@media (max-height: 560px) {
  .shell { --bar-height: 46px; }
  .workspace { padding-block: 12px 20px; }
}
</style>
