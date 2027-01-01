<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { bridge, native } from '../bridge'
import { localVpnAddressState } from '../local-share'
import { maskAccount, validateStream } from '../domain'
import { useAppStore } from '../stores/app'
import PageHeading from '../components/PageHeading.vue'
import SettingRow from '../components/SettingRow.vue'
import SelectValue from '../components/SelectValue'
import StreamQuality from '../components/StreamQuality.vue'
import MoonlightAudioOutput from '../components/MoonlightAudioOutput.vue'
import ToggleSwitch from '../components/ToggleSwitch.vue'
import { ExternalLink, RefreshCw } from 'lucide-vue-next'
import SaveStatus from '../components/SaveStatus.vue'
import ConfirmDialog from '../components/ConfirmDialog.vue'
import FeedbackMessage from '../components/FeedbackMessage.vue'
import type { SunshineDeviceOption } from '../types'
const app = useAppStore()
const route = useRoute()
const router = useRouter()
const application = computed(() => String(route.params.app))
const localAddress = computed(() => app.snapshot.account.authenticated ? app.snapshot.account.localVpnAddress : null)
const localAddressState = computed(() => localVpnAddressState(app.snapshot.account.authenticated, app.snapshot.account.serverRunning || app.snapshot.devices.some(d => d.networkConnected)))
const stream = ref({ ...(app.selectedDevice?.preferences || app.snapshot.preferences.stream) })
const sunshine = ref({ ...app.snapshot.sunshine.config })
const pin = ref('')
const pairingId = ref(app.snapshot.sunshine.pendingPairings[0]?.id || '')
const pairingName = ref('roth')
const feedback = ref('')
const opening = ref(false)
const nextServiceAction = ref<'restart' | 'stop'>()
const controlling = ref(false)
const serviceAction = computed(() => nextServiceAction.value === 'restart' ? '重启' : '停止')
const validation = ref('')
const hasSunshineDevice = (options: SunshineDeviceOption[], value: string) => options.some(option => option.value === value)
let streamSource = JSON.stringify(stream.value)
let sunshineSource = JSON.stringify(sunshine.value)
let streamTarget = app.selectedDeviceId
let streamPending = 0
let sunshinePending = 0
watch(() => app.selectedDevice?.preferences || app.snapshot.preferences.stream, value => {
  if (streamTarget !== app.selectedDeviceId || (!streamPending && JSON.stringify(stream.value) === streamSource)) {
    stream.value = { ...value }
  }
  streamTarget = app.selectedDeviceId
  streamSource = JSON.stringify(value)
}, { deep: true })
watch(() => app.snapshot.sunshine.config, value => {
  if (!sunshinePending && JSON.stringify(sunshine.value) === sunshineSource) sunshine.value = { ...value }
  sunshineSource = JSON.stringify(value)
}, { deep: true })
watch(() => app.snapshot.sunshine.pendingPairings, pairings => {
  if (!pairings.some(pairing => pairing.id === pairingId.value)) pairingId.value = pairings[0]?.id || ''
})
watch(pairingId, () => { pairingName.value = 'roth'; pin.value = ''; validation.value = '' })
watch(() => app.snapshot.sunshine.running, running => { if (!running) nextServiceAction.value = undefined })
async function advanced() {
  if (opening.value || app.loading) return
  opening.value = true
  try {
    await app.run(async () => {
      const message = await bridge.openAdvanced(application.value, application.value === 'moonlight' ? app.selectedDeviceId : null)
      if (message) app.tell(message)
    })
    await app.refreshBackground()
  } finally { opening.value = false }
}
async function copyLocalAddress() {
  if (!localAddress.value) return
  try { await navigator.clipboard.writeText(localAddress.value); app.tell('本机组网地址已复制。') }
  catch { app.tell('无法访问剪贴板，请手动复制组网地址。') }
}
async function saveStream() {
  validation.value = ''; feedback.value = ''
  const preferences = { ...stream.value }
  const error = validateStream(preferences)
  if (error) { validation.value = error; return }
  const deviceId = app.selectedDeviceId
  streamPending++
  try {
    await app.saveSetting(() => bridge.saveStream(deviceId, preferences))
  } finally {
    streamPending--
    if (!streamPending && app.selectedDeviceId === deviceId) {
      stream.value = { ...(app.selectedDevice?.preferences || app.snapshot.preferences.stream) }
    }
  }
}
async function saveSunshine() {
  const settings = { ...sunshine.value }
  sunshinePending++
  try {
    await app.saveSetting(() => bridge.sunshineSettings(settings, false))
  } finally {
    sunshinePending--
    if (!sunshinePending) sunshine.value = { ...app.snapshot.sunshine.config }
  }
}
function saveAutoRetry(autoRetry: boolean) {
  return app.saveSetting(() => bridge.savePreferences({ autoRetry }))
}
async function control(action: 'stop' | 'restart' | 'start') {
  if (app.loading || controlling.value) return
  nextServiceAction.value = undefined
  controlling.value = true
  try {
    await app.run(async () => {
      app.apply(await bridge.sunshineControl(action))
    })
  } finally { controlling.value = false }
}
async function confirmPin() {
  if (!/^\d{4}$/.test(pin.value)) { validation.value = 'PIN 须为四位数字。'; return }
  if (!pairingName.value.trim()) { validation.value = '请输入配对设备名称。'; return }
  validation.value = ''
  const selectedId = pairingId.value || app.snapshot.sunshine.pendingPairings[0]?.id || ''
  const result = await app.run(() => bridge.sunshinePair(pin.value, pairingName.value.trim(), selectedId))
  if (result) { pin.value = ''; pairingName.value = 'roth'; app.apply(result); feedback.value = '配对已确认。' }
}
onMounted(async () => {
  if (route.query.section === 'input') {
    await nextTick()
    document.getElementById('inputSection')?.scrollIntoView({ block: 'start' })
  }
})
onBeforeUnmount(() => { pin.value = '' })
</script>
<template>
  <PageHeading
    :title="application === 'moonlight' ? 'Moonlight · 常用设置' : application === 'sunshine' ? 'Sunshine · 常用设置' : application === 'jiaoyue' ? '皎月连 · 常用设置' : '应用不存在'"
    :description="application === 'moonlight'
      ? (app.selectedDevice ? '当前设备 · ' + app.selectedDevice.displayName : '设置新设备使用的默认画质、窗口、输入和声音。')
      : application === 'sunshine' ? '管理本机采集服务、账号和配对请求。' : application === 'jiaoyue' ? '管理组网连接与本机信息。' : undefined">
    <SaveStatus v-if="application !== 'sunshine'" />
    <button class="secondary advanced-button" :disabled="app.loading || opening" title="打开完整的应用设置" @click="advanced">
      <ExternalLink :size="15" />{{ opening ? '正在打开…' : '高级设置' }}
    </button>
  </PageHeading>
  <template v-if="application === 'moonlight'">
    <FeedbackMessage v-if="app.snapshot.session.stage === 'streaming'" message="保存设备偏好不会中断当前会话。本次连接的即时调整请使用会话悬浮球。"/>
    <div class="settings-groups moonlight">
      <section class="page-section quality">
        <h2>画面与串流</h2>
        <StreamQuality :key="app.selectedDeviceId ?? 'default'" v-model="stream" @commit="saveStream" />
        <FeedbackMessage :message="validation" kind="error"/>
        <SettingRow label="垂直同步" detail="减少画面撕裂，可能略微增加延迟。下次连接生效。">
          <ToggleSwitch :model-value="stream.vsync" label="垂直同步" :disabled="app.loading" @update:model-value="stream.vsync = $event; saveStream()" />
        </SettingRow>
        <SettingRow label="视频编码">
          <select v-model="stream.codec" @change="saveStream" aria-label="视频编码">
            <option value="auto">自动选择</option><option value="h264">H.264</option>
            <option value="hevc">HEVC</option><option value="av1">AV1</option>
          </select>
        </SettingRow>
        <SettingRow label="窗口模式">
          <select v-model="stream.windowMode" @change="saveStream" aria-label="窗口模式">
            <option value="fullscreen">全屏</option><option value="windowed">窗口</option><option value="borderless">无边框</option>
          </select>
        </SettingRow>
      </section>
      <section id="inputSection" class="page-section">
        <h2>鼠标、键盘与手柄</h2>
        <SettingRow label="鼠标控制" detail="游戏使用相对坐标，办公使用绝对坐标。">
          <select v-model="stream.mouseMode" @change="saveStream" aria-label="鼠标控制">
            <option value="game">游戏鼠标</option><option value="office">办公鼠标</option>
          </select>
        </SettingRow>
        <SettingRow label="系统快捷键">
          <select v-model="stream.captureKeys" @change="saveStream" aria-label="系统快捷键">
            <option value="fullscreen">仅全屏捕获</option><option value="always">始终捕获</option><option value="never">不捕获</option>
          </select>
        </SettingRow>
        <SettingRow label="手柄输入">
          <ToggleSwitch :model-value="stream.gamepad" @update:model-value="stream.gamepad = $event; saveStream()" label="手柄输入" />
        </SettingRow>
      </section>
      <section class="page-section">
        <h2>声音与输出</h2>
        <SettingRow label="音频声道">
          <select v-model="stream.audioConfig" @change="saveStream" aria-label="音频声道">
            <option value="stereo">立体声</option><option value="5.1">5.1 环绕声</option><option value="7.1">7.1 环绕声</option>
          </select>
        </SettingRow>
        <SettingRow label="被控端静音运行" detail="开启后只在控制端播放声音。">
          <ToggleSwitch :model-value="!stream.hostAudio" :disabled="app.loading"
            @update:model-value="stream.hostAudio = !$event; saveStream()" label="被控端静音运行" />
        </SettingRow>
        <MoonlightAudioOutput :model-value="stream.audioDevice" :disabled="app.loading"
          @update:model-value="stream.audioDevice = $event; saveStream()" />
      </section>
    </div>
  </template>

  <div v-else-if="application === 'sunshine'" class="settings-groups sunshine">
    <section class="page-section">
      <h2>管理账号与服务</h2>
      <SettingRow label="管理账号">
        <span class="value-text">{{ maskAccount(app.snapshot.preferences.sunshineUsername) || (app.snapshot.sunshine.accountInitialized ? '已有账号，待验证' : '尚未设置') }}</span>
        <button class="tiny-button" @click="router.push('/setup')">设置 / 验证账号</button>
      </SettingRow>
      <SettingRow label="服务状态">
        <span class="status-label" :class="{ good: app.snapshot.sunshine.ready }" role="status">
          {{ controlling ? '正在处理…' : app.snapshot.sunshine.ready ? '已就绪' : app.snapshot.sunshine.running ? '正在准备' : '未启动' }}
        </span>
        <template v-if="app.snapshot.sunshine.running">
          <button class="tiny-button" :disabled="app.loading" @click="nextServiceAction = 'restart'"><RefreshCw :size="14" />重启</button>
          <button class="tiny-button destructive" :disabled="app.loading" @click="nextServiceAction = 'stop'">停止</button>
        </template>
        <button v-else class="small-button" :disabled="app.loading" @click="control('start')">启动</button>
      </SettingRow>
      <SettingRow label="配置界面语言"><span class="value-text">简体中文</span></SettingRow>
      <SettingRow v-if="app.snapshot.sunshine.external" label="运行方式"><span class="value-text">复用已有 Windows 服务</span></SettingRow>
    </section>
    <section class="page-section">
      <h2>配对确认</h2>
      <SettingRow label="待配对设备">
        <select v-if="app.snapshot.sunshine.pendingPairings.length" v-model="pairingId" aria-label="待配对设备">
          <SelectValue />
          <option v-for="pairing in app.snapshot.sunshine.pendingPairings" :key="pairing.id" :value="pairing.id">{{ pairing.name || '新设备' }}</option>
        </select>
        <span v-else class="value-text">{{ app.snapshot.sunshine.credentialValid ? '暂无配对请求' : '验证管理账号后读取' }}</span>
      </SettingRow>
      <SettingRow label="配对设备名称">
        <input v-model="pairingName" class="text-input" maxlength="128" required aria-label="配对设备名称" />
      </SettingRow>
      <SettingRow label="四位 PIN" detail="请核对请求。确认后将授权对方进入本机桌面。">
        <input v-model="pin" class="text-input small" inputmode="numeric" autocomplete="off" maxlength="4"
          aria-label="确认四位 PIN" placeholder="四位 PIN" />
        <button class="small-button" :disabled="app.loading || !app.snapshot.sunshine.credentialValid" @click="confirmPin">确认</button>
      </SettingRow>
      <FeedbackMessage :message="validation" kind="error" />
      <FeedbackMessage :message="feedback" kind="success" />
    </section>
    <section class="page-section capture-section">
      <div class="panel-header-row"><h2>采集与音频</h2><SaveStatus /></div>
      <SettingRow label="采集显示器" detail="自动读取 Windows 可用显示器，留空由 Sunshine 自动选择。">
        <select v-model="sunshine.outputName" :disabled="!native || app.loading" @change="saveSunshine" aria-label="采集显示器">
          <SelectValue />
          <option value="">自动选择</option>
          <option v-if="sunshine.outputName && !hasSunshineDevice(app.snapshot.sunshine.devices.outputs, sunshine.outputName)" :value="sunshine.outputName">
            {{ sunshine.outputName }}（当前配置）
          </option>
          <option v-for="device in app.snapshot.sunshine.devices.outputs" :key="device.value" :value="device.value">{{ device.label }}</option>
        </select>
      </SettingRow>
      <SettingRow label="音频设备" detail="自动读取 Windows 活动的播放设备，留空由 Sunshine 自动选择。">
        <select v-model="sunshine.audioSink" :disabled="!native || app.loading" @change="saveSunshine" aria-label="Sunshine 音频设备">
          <SelectValue />
          <option value="">自动选择</option>
          <option v-if="sunshine.audioSink && !hasSunshineDevice(app.snapshot.sunshine.devices.audioSinks, sunshine.audioSink)" :value="sunshine.audioSink">
            {{ sunshine.audioSink }}（当前配置）
          </option>
          <option v-for="device in app.snapshot.sunshine.devices.audioSinks" :key="device.value" :value="device.value">{{ device.label }}</option>
        </select>
      </SettingRow>
      <SettingRow label="显卡适配器" detail="自动读取 Windows 显卡，留空由 Sunshine 自动选择。">
        <select v-model="sunshine.adapterName" :disabled="!native || app.loading" @change="saveSunshine" aria-label="Sunshine 显卡适配器">
          <SelectValue />
          <option value="">自动选择</option>
          <option v-if="sunshine.adapterName && !hasSunshineDevice(app.snapshot.sunshine.devices.adapters, sunshine.adapterName)" :value="sunshine.adapterName">
            {{ sunshine.adapterName }}（当前配置）
          </option>
          <option v-for="device in app.snapshot.sunshine.devices.adapters" :key="device.value" :value="device.value">{{ device.label }}</option>
        </select>
      </SettingRow>
      <SettingRow label="手柄驱动">
        <select v-model="sunshine.gamepadDriver" :disabled="!native || app.loading" @change="saveSunshine" aria-label="Sunshine 手柄驱动">
          <option value="all">所有可用驱动程序</option>
          <option value="virtualhid">Virtual HID Driver</option>
          <option value="vigembus">ViGEmBus</option>
          <option value="none">禁用手柄</option>
        </select>
      </SettingRow>
      <SettingRow label="手柄类型">
        <select v-model="sunshine.gamepad" :disabled="!native || app.loading" @change="saveSunshine" aria-label="Sunshine 手柄类型">
          <option value="auto">自动选择</option>
          <option value="x360">Xbox 360</option>
          <option value="xone">Xbox One</option>
          <option value="xseries">Xbox Series</option>
          <option value="generic">通用 HID</option>
          <option value="ds4">PS4</option>
          <option value="ds5">PS5</option>
          <option value="switch">Nintendo Switch Pro</option>
        </select>
      </SettingRow>
      <p class="setting-detail restart-note">采集配置修改后可能需要重启服务，重启会影响正在接受的控制。</p>
    </section>
    <section class="page-section published-apps">
      <h2>远程应用</h2>
      <SettingRow label="已发布应用"><span class="value-text">{{ app.snapshot.sunshine.apps.map(a => a.name).join(' · ') || '尚未读取' }}</span></SettingRow>
    </section>
    <ConfirmDialog v-if="nextServiceAction" :title="serviceAction + ' Sunshine 服务？'" :confirm="serviceAction + '服务'"
      :disabled="app.loading" @cancel="nextServiceAction = undefined" @confirm="control(nextServiceAction)">
      {{ serviceAction }}服务可能中断本机正在接受的远程控制。请先确认对方已保存工作。
    </ConfirmDialog>
  </div>

  <div v-else-if="application === 'jiaoyue'" class="settings-groups jiaoyue">
    <section class="page-section">
      <h2>账号</h2>
      <SettingRow label="账号状态">
        <span class="status-label" :class="{ good: app.snapshot.account.authenticated }">{{ app.snapshot.account.authenticated ? '已登录' : '未登录' }}</span>
        <button class="tiny-button" @click="router.push(app.snapshot.account.authenticated ? '/account' : '/login')">
          {{ app.snapshot.account.authenticated ? '查看账号' : '登录账号' }}
        </button>
      </SettingRow>
      <SettingRow label="本机名称"><span class="value-text">{{ app.snapshot.account.localName || '登录后读取' }}</span></SettingRow>
    </section>
    <section class="page-section network">
      <h2>组网信息</h2>
      <SettingRow label="主要连接方式"><span class="value-text">组网模式</span></SettingRow>
      <SettingRow label="网络抖动重试" detail="最多尝试三次，密码或授权失败立即停止。">
        <ToggleSwitch :model-value="app.snapshot.preferences.autoRetry" :disabled="app.loading" @update:model-value="saveAutoRetry" label="网络抖动重试" />
      </SettingRow>
      <SettingRow label="本机识别码">
        <span class="value-text">{{ app.snapshot.account.authenticated ? app.snapshot.account.localCode || '尚未读取' : '登录后读取' }}</span>
      </SettingRow>
      <SettingRow label="本机组网地址" :detail="localAddress ? '可供对方关联本机。' : undefined">
        <span class="value-text" aria-label="本机组网地址">{{ localAddress || localAddressState }}</span>
        <button type="button" class="tiny-button" :disabled="!localAddress" @click="copyLocalAddress">复制地址</button>
      </SettingRow>
    </section>
    <section class="page-section">
      <h2>远程协助</h2>
      <SettingRow label="本机接受控制">
        <span class="status-label" :class="{ good: app.snapshot.account.serverRunning }">{{ app.snapshot.account.serverRunning ? '服务已开启' : '服务未开启' }}</span>
        <button class="tiny-button" @click="router.push('/assist')">准备本机 →</button>
      </SettingRow>
      <SettingRow label="连接其他电脑">
        <button class="tiny-button" @click="router.push({ path: '/assist', query: { mode: 'other' } })">识别码、密码与组网地址连接 →</button>
      </SettingRow>
    </section>
  </div>
</template>

<style scoped>
.advanced-button { font-size: var(--small); }
.restart-note { padding: 10px 0; border-top: 1px solid var(--divider); }
@container content (min-width: 770px) {
  .moonlight, .sunshine, .jiaoyue { grid-template-columns: repeat(2, minmax(0, 1fr)); }
  .quality, .capture-section, .published-apps { grid-column: 1 / -1; }
  .published-apps { display: flex; align-items: center; gap: 20px; padding-block: 8px; }
  .published-apps h2 { flex: none; margin: 0; }
  .published-apps :deep(.setting-row) { flex: 1; justify-content: flex-end; }
  .published-apps :deep(.setting-control) { max-width: 70%; }
  .sunshine > section:not(.capture-section) :deep(.setting-control) { max-width: 65%; }
  .sunshine > section:not(.capture-section) :deep(.setting-control .text-input.small) { width: 96px; }
  .sunshine > section:nth-child(2) :deep(.setting-row:last-of-type) { align-items: flex-start; }
  .network { grid-row: 1 / span 2; grid-column: 2; }
  .jiaoyue :deep(.setting-control) { max-width: 64%; }
  .moonlight > section:not(.quality) :deep(.setting-control select),
  .moonlight > section:not(.quality) :deep(.text-input) { width: 148px; }
}
</style>
