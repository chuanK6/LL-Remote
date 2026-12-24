<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, watch } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { Monitor, AudioLines, Eye, Activity, Pencil, ArrowLeft, ArrowRight, Plus, Gamepad2, MonitorUp, ChevronDown, Star, History, Power } from 'lucide-vue-next'
import { bridge } from '../bridge'
import { deviceName, formatTime, hasActiveDeviceSession, onlineDeviceName, sourceLabel, stageLabel, statusLabel } from '../domain'
import { useAppStore } from '../stores/app'
import DeviceWallpaper from '../components/DeviceWallpaper.vue'
import DeviceEditor from '../components/DeviceEditor.vue'
import FeedbackMessage from '../components/FeedbackMessage.vue'
import PageHeading from '../components/PageHeading.vue'
import SelectValue from '../components/SelectValue'
const app = useAppStore()
const route = useRoute()
const router = useRouter()
const editing = ref(false)
const activeOptions = ref<HTMLDetailsElement>()
function closeOptions(focus = false) {
  if (!activeOptions.value?.open) return
  activeOptions.value.open = false
  if (focus) activeOptions.value.querySelector('summary')?.focus()
}
function dismissMenu(event: PointerEvent) {
  if (!activeOptions.value?.contains(event.target as Node)) closeOptions()
}
onMounted(() => document.addEventListener('pointerdown', dismissMenu))
onBeforeUnmount(() => document.removeEventListener('pointerdown', dismissMenu))
const association = ref('')
const favoriteDetail = computed(() => route.name === 'favorite-device')
const historyDetail = computed(() => route.name === 'history-device' || route.name === 'saved-history-device' || favoriteDetail.value)
const record = computed(() => route.name === 'history-device' ? app.snapshot.history.find(entry => entry.id === route.params.id) : null)
const device = computed(() => {
  const id = route.name === 'history-device' ? record.value?.deviceId : route.params.id
  return app.snapshot.devices.find(device => device.id === id)
})
const recordedAt = computed(() => record.value?.connectedAt || device.value?.lastConnectedAt)
const heading = computed(() => {
  const selected = device.value
  if (!selected) return ''
  return !historyDetail.value && selected.accountOnline ? onlineDeviceName(selected) : deviceName(selected)
})
const session = computed(() => device.value && hasActiveDeviceSession(device.value.id, app.snapshot.session) ? app.snapshot.session : null)
const streaming = computed(() => session.value?.stage === 'streaming')
const networkConnected = computed(() => device.value?.networkConnected === true)
const associationCandidates = computed(() => app.snapshot.devices.filter(d => d.natId && d.id !== device.value?.id))
const quickApps = computed(() => device.value?.quickApps.filter(name => device.value!.apps.some(a => a.name === name)) || [])
watch(device, value => { if (value) app.selectedDeviceId = value.id }, { immediate: true })
async function connect(application = 'Desktop', viewing = false) {
  const deviceId = device.value?.id
  if (!deviceId) return
  const direct = device.value?.source === 'direct' || (!!device.value?.directAddress && record.value?.method === 'IP 直连')
  await app.connect({ deviceId, app: application, viewing, ...(direct && device.value?.source !== 'direct' ? { direct: true } : {}) })
  if (direct) {
    if (app.error?.code === 'ADDRESS_REQUIRED') await router.push({ name: 'direct', query: { device: deviceId, ...(viewing ? { viewing: '1' } : {}) } })
    return
  }
  if (app.error?.reauthenticate || app.error?.code === 'ADDRESS_REQUIRED') await router.push({ path: '/assist', query: { mode: 'other', device: deviceId, ...(viewing ? { viewing: '1' } : {}) } })
  if (app.error?.code === 'LOGIN_REQUIRED') await router.push('/login')
}
async function watchDesktop() {
  if (streaming.value && session.value?.id) {
    await app.run(async () => {
      app.snapshot.session = await bridge.updateSession(session.value!.id!, { kind: 'viewing', enabled: true })
      await bridge.showRemoteWindow()
      app.tell('已进入观看模式。')
    })
  } else {
    await connect('Desktop', true)
  }
}
async function associate() { if (device.value && association.value) await app.run(async () => { app.apply(await bridge.associateHost(device.value!.id, association.value)); app.tell('设备关联已保存。') }) }
async function toggleFavorite() {
  const selected = device.value
  if (!selected) return
  await app.run(async () => {
    app.apply(await bridge.editDevice({
      deviceId: selected.id, displayName: deviceName(selected), favorite: !selected.favorite,
      note: selected.note, wallpaperPath: null, resetWallpaper: false,
    }))
    app.tell(selected.favorite ? '已取消收藏。' : '已收藏设备。')
  })
}
function backToHistory() {
  return router.push({ path: favoriteDetail.value ? '/favorites' : '/history', query: {
    ...(!favoriteDetail.value && typeof route.query.device === 'string' ? { device: route.query.device } : {}),
    ...(typeof route.query.search === 'string' ? { search: route.query.search } : {}),
  } })
}
function showHistory() { if (device.value) return router.push({ path: '/history', query: { device: device.value.id } }) }
</script>
<template>
  <button v-if="historyDetail" class="tiny-button history-return" @click="backToHistory">
    <ArrowLeft :size="16" aria-hidden="true" />{{ favoriteDetail ? '返回收藏设备' : '返回连接记录' }}
  </button>
  <template v-if="device">
    <header class="device-header">
      <h1 :title="heading">{{ heading }}</h1>
      <button class="plain-icon favorite-button" :class="{ favorited: device.favorite }"
        :aria-label="device.favorite ? '取消收藏' : '收藏设备'" :title="device.favorite ? '取消收藏' : '收藏设备'"
        :aria-pressed="device.favorite" :disabled="app.loading" @click="toggleFavorite">
        <Star :size="20" :fill="device.favorite ? 'currentColor' : 'none'" aria-hidden="true" />
      </button>
      <button class="secondary edit-device" aria-label="编辑设备" @click="editing = true">
        <Pencil :size="15" />编辑设备
      </button>
    </header>
    <div v-if="historyDetail || !streaming" class="device-source-line">
      <span v-if="historyDetail">
        {{ favoriteDetail ? '收藏设备' : record?.method || '连接记录' }}
        <template v-if="recordedAt"> · {{ formatTime(recordedAt) }}</template>
        <template v-if="device.peerCode">{{ record?.method.includes('识别码') ? ' ' : ' · 识别码 ' }}{{ device.peerCode }}</template>
      </span>
      <template v-else>
        <span class="status-label" :class="{ good: networkConnected || device.accountOnline || device.status === 'online' }">
          {{ statusLabel(networkConnected || device.accountOnline ? 'online' : device.status) }}
        </span>
        <span>{{ device.accountOnline ? '同账号设备' : sourceLabel(device.source) }}<template v-if="device.peerCode"> · {{ device.peerCode }}</template></span>
        <span v-if="device.lastConnectedAt">最近连接 {{ formatTime(device.lastConnectedAt) }}</span>
      </template>
      <button v-if="(device.source === 'direct' || device.directAddress) && !session" class="tiny-button"
        @click="router.push({ name: 'direct', query: { device: device.id } })">{{ device.source === 'direct' ? '更换直连地址' : '使用 IP 直连' }}</button>
      <button v-if="!historyDetail" class="tiny-button" @click="showHistory"><History :size="14" />连接记录</button>
    </div>
    <p v-if="device.note" class="setting-detail device-note">{{ device.note }}</p>
    <div v-if="historyDetail && (session || networkConnected)" class="record-session-actions">
      <button v-if="streaming" class="secondary" :disabled="app.loading" @click="app.run(() => bridge.showSession())">会话设置</button>
      <button class="secondary" :disabled="app.loading" @click="app.disconnectDevice(device.id)">断开连接</button>
    </div>
    <div v-if="streaming && !historyDetail" class="connection-banner active-control" aria-label="设备连接状态">
      <div class="active-status" role="status"><Eye v-if="session?.viewing" :size="21" aria-hidden="true" /><MonitorUp v-else :size="21" aria-hidden="true" /><strong>{{ session?.viewing ? '观看中' : '远控中' }}</strong><span>{{ session?.viewing ? '仅观看此电脑，无法操作' : '本机正在控制此电脑' }}</span></div>
      <div class="active-actions">
        <button class="secondary" :disabled="app.loading" @click="app.disconnectDevice(device.id)">断开所有远控</button>
        <details ref="activeOptions" class="active-options" @keydown.esc.prevent="closeOptions(true)"
          @focusout="!($event.currentTarget as HTMLElement).contains($event.relatedTarget as Node | null) && closeOptions()">
          <summary aria-label="更多远控操作" title="更多远控操作"><ChevronDown :size="17" /></summary>
          <div @click="closeOptions(true)">
            <button :disabled="app.loading" @click="app.run(() => bridge.showSession())">会话设置</button>
            <button @click="showHistory">连接记录</button>
          </div>
        </details>
      </div>
    </div>
    <div v-else-if="!historyDetail && (networkConnected || session)" class="connection-banner" role="status" aria-label="设备连接状态">
      <div><strong>{{ networkConnected ? '皎月连已连接' : stageLabel(session?.stage || 'idle') }}</strong><p v-if="networkConnected && session">{{ stageLabel(session.stage) }}</p></div>
      <div class="banner-actions">
        <button v-if="session?.stage === 'pairing'" class="small-button" @click="router.push('/pairing')">查看配对 PIN</button>
        <button class="secondary" :disabled="app.loading" @click="app.disconnectDevice(device.id)">{{ app.disconnectingDeviceId === device.id ? '正在断开' : '断开连接' }}</button>
      </div>
    </div>
    <section class="desktop-card">
      <div v-if="streaming" class="cover active-cover">
        <DeviceWallpaper :path="device.wallpaper" />
        <div class="active-cover-content">
          <p><MonitorUp :size="20" aria-hidden="true" />已建立远程连接</p>
          <button class="primary" :disabled="app.loading" @click="app.run(() => bridge.showRemoteWindow())">显示远控窗口</button>
        </div>
      </div>
      <button v-else class="cover" type="button" :aria-label="'进入 ' + heading + ' 的桌面'"
        :disabled="app.busy || app.loading" @click="connect()">
        <DeviceWallpaper :path="device.wallpaper" />
        <span class="enter">
          <span v-if="session" class="spinner" />{{ session ? '连接进行中' : '进入桌面' }}<ArrowRight :size="18" />
        </span>
      </button>
      <div class="tools">
        <button class="tool" @click="router.push('/app/moonlight')"><Monitor class="icon"/>画质设置</button>
        <button class="tool" @click="router.push({ path: '/app/moonlight', query: { section: 'input' } })"><AudioLines class="icon"/>输入与声音</button>
        <button class="tool" :class="{ 'viewing-active': streaming && session?.viewing }" :disabled="app.loading || (app.busy && !streaming)" @click="watchDesktop"><Eye class="icon"/>观看模式</button>
        <button class="tool" @click="router.push({ path: '/diagnostics', query: { device: device.id } })"><Activity class="icon"/>连接诊断</button>
      </div>
    </section>
    <h2 class="quick-title">快速启动</h2>
    <section class="quick-area" aria-label="快速启动">
      <button v-for="name in quickApps" :key="name" class="quick-card" :title="name" :disabled="app.busy || app.loading" @click="connect(name)">
        <span class="quick-icon"><Monitor v-if="name === 'Desktop'" :size="20"/><Gamepad2 v-else :size="20"/></span>
        <span class="truncate">{{ name }}</span>
      </button>
      <button class="quick-card add" @click="router.push('/quick-apps/' + device.id)"><Plus :size="18" />添加</button>
    </section>
    <FeedbackMessage v-if="!session && !networkConnected && device.source === 'code' && device.status === 'unknown'" message="这是已保存的连接设备。连接时会检查对方状态。"/>
    <section v-if="device.source === 'existing' && !device.natId" class="page-section association">
      <h2>关联皎月连主机</h2>
      <p class="setting-detail">已有配对保留在 Moonlight 中，关联后可以自动准备组网。</p>
      <div class="association-row">
        <select v-model="association" aria-label="关联主机">
          <SelectValue />
          <option value="">选择同一台设备</option>
          <option v-for="host in associationCandidates" :key="host.id" :value="host.natId || ''">{{ deviceName(host) }}</option>
        </select>
        <button class="small-button" :disabled="!association" @click="associate">保存关联</button>
      </div>
    </section>
    <div class="host-info"><Power :size="14" aria-hidden="true" />本机 · <span>{{ app.snapshot.preferences.preventSleep ? '防休眠已开启' : '防休眠已关闭' }} · {{ app.snapshot.preferences.autostart ? '开机自启动已开启' : '开机自启动已关闭' }}</span></div>
    <DeviceEditor v-if="editing" :device="device" @close="editing = false"/>
  </template><template v-else>
    <PageHeading v-if="historyDetail" :title="record?.peerCode ? `识别码 ${record.peerCode}` : '连接记录详情'" description="此记录的设备资料已移除。连接记录仍保留，可返回列表查看其他记录。"/>
    <PageHeading v-else title="设备不存在" description="设备已移除或不属于当前账号。"/>
    <p v-if="historyDetail && record" class="setting-detail">{{ record.method }} · {{ formatTime(record.connectedAt) }}</p>
    <button v-if="!historyDetail" class="primary" @click="router.push('/assist')">开始协助</button>
  </template>
</template>
<style scoped>
.history-return { margin: -6px 0 10px -8px; }
.device-header { display: flex; align-items: center; gap: 8px; margin-bottom: 2px; }
.device-header h1 { min-width: 0; }
.edit-device { flex: none; margin-left: auto; padding-inline: 12px; font-size: var(--small); }
.favorite-button.favorited { color: var(--favorite); }
.favorite-button:enabled:hover { color: var(--favorite); background: var(--warning-soft); }
.device-source-line, .host-info, .record-session-actions, .association-row {
  display: flex; flex-wrap: wrap; align-items: center; gap: 6px 16px;
  font-size: var(--small); color: var(--muted); overflow-wrap: anywhere;
}
.device-source-line { margin: 4px 0 15px; }
.device-source-line .tiny-button { margin-left: auto; }
.device-note { margin: -6px 0 var(--gap); }
.record-session-actions { margin-bottom: var(--gap); justify-content: end; }
.active-status, .active-actions { display: flex; align-items: center; gap: 10px; }
.active-status strong { white-space: nowrap; }
.active-status span { padding-left: 10px; border-left: 1px solid var(--accent-border); }
.active-options { position: relative; }
.active-options summary { display: grid; place-items: center; width: 32px; height: 32px; cursor: pointer; list-style: none; border-radius: var(--radius-sm); }
.active-options[open] summary, .active-options summary:hover { background: var(--accent-border); }
.active-options > div {
  position: absolute; z-index: 2; right: 0; top: calc(100% + 5px); display: grid; min-width: 124px;
  padding: 5px; border: 1px solid var(--line); border-radius: var(--radius); color: var(--text);
  background: var(--surface); box-shadow: var(--shadow-popup);
}
.active-options button { padding: 8px 10px; text-align: left; border-radius: var(--radius-sm); }
.active-options button:hover { background: var(--accent-soft); }
.desktop-card { background: var(--surface); border: 1px solid var(--line); border-radius: var(--radius-lg); }
.cover {
  display: flex; position: relative; width: 100%; height: clamp(160px, min(33cqw, 34vh), 340px);
  align-items: end; justify-content: start; overflow: hidden;
  border-radius: var(--radius-lg) var(--radius-lg) 0 0; background: var(--ink);
}
.cover :deep(.cover-art) { position: absolute; inset: 0; }
.enter, .active-cover-content { position: relative; margin: clamp(16px, 3.2cqw, 30px); }
.enter {
  display: inline-flex; align-items: center; gap: 16px; padding: 10px 18px;
  border-radius: var(--radius); box-shadow: 0 2px 8px #142e4a24; font-weight: var(--strong);
  color: var(--ink); background: var(--surface); transition: background-color var(--fast), color var(--fast);
}
.cover:enabled:is(:hover, :focus-visible) .enter { background: var(--accent); color: white; }
.cover:disabled .enter { background: var(--disabled-bg); color: var(--muted); }
.active-cover::after { content: ''; position: absolute; inset: 0; background: var(--scrim); }
.active-cover-content { display: grid; justify-items: start; gap: 12px; color: white; z-index: 1; }
.active-cover-content p { display: flex; align-items: center; gap: 10px; font-size: 18px; font-weight: var(--strong); text-shadow: 0 1px 4px #101828; }
.tools { display: grid; grid-template-columns: repeat(4, minmax(0, 1fr)); padding: 7px; gap: 4px; }
.tool, .quick-card { display: flex; align-items: center; gap: 9px; color: var(--text); border-radius: var(--radius); }
.tool { min-height: 42px; justify-content: center; }
.tool:enabled:hover, .tool.viewing-active { background: var(--accent-soft); color: var(--accent); }
.tool:disabled { color: var(--disabled); }
.quick-title { margin: var(--space-6) 0 var(--space-3); }
.quick-area { display: grid; grid-template-columns: repeat(auto-fit, minmax(172px, 1fr)); gap: 12px; }
.quick-card {
  min-height: 66px; padding: 12px 15px; background: var(--surface);
  border: 1px solid var(--line); border-radius: var(--radius-lg); min-width: 0;
}
.quick-card.add { justify-content: center; color: var(--muted); background: transparent; border-style: dashed; border-color: var(--control-border); }
.quick-card:enabled:hover { color: var(--accent); border-color: var(--accent-border); background: var(--accent-soft); }
.quick-card:disabled { opacity: .62; }
.quick-icon {
  display: grid; place-items: center; width: 36px; height: 36px; flex: none;
  border-radius: var(--radius); background: var(--accent-soft); color: var(--accent);
}
.association { margin-top: var(--gap); }
.association-row { margin-top: 14px; }
.host-info { margin-top: 20px; gap: 6px; font-size: var(--caption); }
@container content (max-width: 610px) {
  .tool { gap: 5px; font-size: var(--small); }
  .quick-area { grid-template-columns: repeat(auto-fit, minmax(138px, 1fr)); gap: 8px; }
  .quick-card { min-height: 54px; padding: 8px; }
}
@container content (max-width: 448px) {
  .tools { grid-template-columns: repeat(2, 1fr); }
}
@media (max-height: 500px) {
  .cover { height: 126px; }
  .device-source-line { margin-block: 2px 8px; }
  .tool { min-height: 34px; }
}
</style>
