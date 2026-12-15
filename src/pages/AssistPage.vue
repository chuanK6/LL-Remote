<script lang="ts">
type AssistPasswordDraft = {
  owner: string | null; ownerRevision: number
  connection: string; web: string; connectionEdited: boolean; webEdited: boolean
  connectionRevision: number; webRevision: number
}
// Unsaved form input survives route changes in this window, without disk storage.
const assistPasswordDrafts = new WeakMap<object, AssistPasswordDraft>()
</script>

<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, watch } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import SegmentedControl from '../components/SegmentedControl.vue'
import PasswordField from '../components/PasswordField.vue'
import ConnectionGraphic from '../components/ConnectionGraphic.vue'
import { Copy, ArrowRight, Eye, EyeOff, MonitorDown, MonitorUp, ShieldCheck, ChevronRight, Network } from 'lucide-vue-next'
import { bridge, native } from '../bridge'
import { formatLocalShare, localVpnAddressState } from '../local-share'
import { useAppStore } from '../stores/app'
import PageHeading from '../components/PageHeading.vue'
import FeedbackMessage from '../components/FeedbackMessage.vue'
import ToggleSwitch from '../components/ToggleSwitch.vue'
import AnnotationHostNotice from '../components/AnnotationHostNotice.vue'

const app = useAppStore()
const route = useRoute()
const router = useRouter()
const device = computed(() => app.snapshot.devices.find(d => d.id === route.query.device))
const directions = [
  { id: 'self', label: '让对方连接我', icon: MonitorDown },
  { id: 'other', label: '连接对方电脑', icon: MonitorUp },
]
const mode = ref(route.query.mode === 'other' ? 'other' : 'self')
const code = ref(device.value?.peerCode || '')
const password = ref('')
const hostAddress = ref(device.value?.address || '')
const passwordDraft = assistPasswordDrafts.get(app) || {
  owner: null, ownerRevision: 0,
  connection: '', web: '', connectionEdited: false, webEdited: false,
  connectionRevision: 0, webRevision: 0,
}
assistPasswordDrafts.set(app, passwordDraft)
function confirmedPasswordAccount(): string | null {
  const { authenticated, username } = app.snapshot.account
  return authenticated && username?.trim() ? username : null
}
function syncPasswordDraftOwner(): boolean {
  const owner = confirmedPasswordAccount()
  if (!owner || owner === passwordDraft.owner) return false
  const changed = passwordDraft.owner !== null
  passwordDraft.owner = owner
  passwordDraft.ownerRevision++
  if (!changed) return false
  passwordDraft.connection = ''
  passwordDraft.web = ''
  passwordDraft.connectionEdited = false
  passwordDraft.webEdited = false
  passwordDraft.connectionRevision++
  passwordDraft.webRevision++
  return true
}
syncPasswordDraftOwner()
const localPassword = ref(passwordDraft.connection)
const webPassword = ref(passwordDraft.web)
const savedConnectionPassword = ref('')
const showConnectionPassword = ref(false)
const passwordsLoading = ref(false)
const validation = ref('')
const invalidField = ref('')
function invalid(field: string, message: string) {
  invalidField.value = field
  validation.value = message
  document.getElementById(field)?.focus()
}
watch([code, password, hostAddress], () => { invalidField.value = ''; validation.value = '' })
watch(mode, () => { showConnectionPassword.value = false })
const acceptingChange = ref<'starting' | 'stopping' | null>(null)
const localAccessCode = computed(() => app.snapshot.account.authenticated ? app.snapshot.account.localCode : null)
const localAddress = computed(() => app.snapshot.account.authenticated ? app.snapshot.account.localVpnAddress : null)
const networkActive = computed(() => app.snapshot.account.serverRunning || app.snapshot.devices.some(d => d.networkConnected))
const localAddressState = computed(() => localVpnAddressState(app.snapshot.account.authenticated, networkActive.value))
const sharingActive = computed(() => app.snapshot.preferences.acceptControl && app.snapshot.account.authenticated && app.snapshot.account.serverRunning)
const shareText = computed(() => sharingActive.value && !passwordsLoading.value
  ? formatLocalShare({ accessCode: localAccessCode.value, connectionPassword: savedConnectionPassword.value, vpnAddress: localAddress.value })
  : null)
let active = true, passwordEpoch = 0, passwordReadQueued = false
let passwordRead: Promise<void> | undefined

async function readPasswords(force = false): Promise<void> {
  if (!active || !native || !confirmedPasswordAccount()) return
  if (passwordRead) {
    if (force) passwordReadQueued = true
    return passwordRead
  }
  passwordsLoading.value = true
  passwordRead = (async () => {
    try {
      do {
        passwordReadQueued = false
        const account = confirmedPasswordAccount()
        const epoch = passwordEpoch
        if (!account) break
        try {
          const value = await bridge.localServerPasswords()
          if (!active || epoch !== passwordEpoch || confirmedPasswordAccount() !== account) continue
          savedConnectionPassword.value = value.connectionPassword
          if (!passwordDraft.connectionEdited && value.connectionPassword) {
            localPassword.value = value.connectionPassword
            passwordDraft.connection = value.connectionPassword
          }
          if (!passwordDraft.webEdited && value.webPassword) {
            webPassword.value = value.webPassword
            passwordDraft.web = value.webPassword
          }
        } catch {
          if (active && epoch === passwordEpoch && confirmedPasswordAccount() === account) savedConnectionPassword.value = ''
        }
      } while (active && confirmedPasswordAccount() && passwordReadQueued)
    } finally {
      passwordsLoading.value = false
      passwordRead = undefined
    }
  })()
  await passwordRead
}
onMounted(() => readPasswords())
watch([() => app.snapshot.account.authenticated, () => app.snapshot.account.username, () => app.snapshot.account.serverRunning], () => {
  if (syncPasswordDraftOwner()) {
    localPassword.value = passwordDraft.connection
    webPassword.value = passwordDraft.web
  }
  passwordEpoch++
  savedConnectionPassword.value = ''
  showConnectionPassword.value = false
  void readPasswords(true)
})
async function connect() {
  validation.value = ''
  const cleanCode = code.value.replace(/\s/g, '')
  if (!/^\d{4,32}$/.test(cleanCode)) return invalid('peerCode', '请输入 4–32 位数字访问码。')
  if (!password.value && !device.value?.credentialRef) return invalid('peerPassword', '首次连接需要填写对方的连接密码。')
  const address = hostAddress.value.trim()
  if (!address) return invalid('peerAddress', '请输入对方的组网地址。')
  await app.connect({ deviceId: device.value?.id, peerCode: cleanCode, password: password.value || undefined, address, app: 'Desktop', ...(route.query.viewing === '1' ? { viewing: true } : {}) })
  if (!app.error) password.value = ''
  if (app.error?.code === 'LOGIN_REQUIRED') await router.push('/login')
}
async function accepting(enabled: boolean) {
  if (acceptingChange.value || app.loading) return
  const account = app.snapshot.account.username, ownerRevision = passwordDraft.ownerRevision
  const connection = localPassword.value, web = webPassword.value
  const connectionRevision = passwordDraft.connectionRevision, webRevision = passwordDraft.webRevision
  acceptingChange.value = enabled ? 'starting' : 'stopping'
  const result = await app.run(() => bridge.acceptControl(enabled, connection, web))
    .finally(() => { acceptingChange.value = null })
  if (!result || ownerRevision !== passwordDraft.ownerRevision || app.snapshot.account.username !== account || (result.account.authenticated && result.account.username !== account)) return
  if (enabled && connectionRevision === passwordDraft.connectionRevision) passwordDraft.connectionEdited = false
  if (enabled && webRevision === passwordDraft.webRevision) passwordDraft.webEdited = false
  app.apply(result)
  if (result.preferences.acceptControl === enabled) app.tell(enabled ? '已开启本机接受控制。' : '已停止本机接受控制。')
  await readPasswords(true)
}
function editConnectionPassword(event: Event) {
  localPassword.value = (event.target as HTMLInputElement).value
  passwordDraft.connection = localPassword.value
  passwordDraft.connectionEdited = true
  passwordDraft.connectionRevision++
}
function editWebPassword(event: Event) {
  webPassword.value = (event.target as HTMLInputElement).value
  passwordDraft.web = webPassword.value
  passwordDraft.webEdited = true
  passwordDraft.webRevision++
}
async function copyCode() {
  if (!localAccessCode.value) return
  try { await navigator.clipboard.writeText(localAccessCode.value); app.tell('访问码已复制。') }
  catch { app.tell('无法访问剪贴板，请手动复制访问码。') }
}
async function copyAll() {
  if (!shareText.value) return
  try { await navigator.clipboard.writeText(shareText.value); app.tell('访问码、连接密码和组网地址已全部复制。') }
  catch { app.tell('无法访问剪贴板，请手动复制本机连接信息。') }
}
onBeforeUnmount(() => {
  active = false
  passwordEpoch++
  password.value = ''
  localPassword.value = ''
  webPassword.value = ''
  savedConnectionPassword.value = ''
})
</script>

<template>
  <PageHeading title="开始协助">
    <SegmentedControl v-model="mode" label="协助方向" :options="directions" />
  </PageHeading>

  <div v-if="mode === 'self'" class="host-layout">
    <section class="panel preparation">
      <div class="host-summary">
        <ConnectionGraphic :ready="sharingActive && app.snapshot.sunshine.ready" />
        <div class="host-state">
          <h2>本机接受控制</h2>
          <div class="service-status" aria-label="本机服务状态" role="status">
            <template v-if="acceptingChange">
              <span class="spinner" aria-hidden="true" />{{ acceptingChange === 'starting' ? '正在开启本机接受控制…' : '正在停止本机接受控制…' }}
            </template>
            <template v-else>
              <span class="status-label" :class="{ good: app.snapshot.account.serverRunning }">组网{{ app.snapshot.account.serverRunning ? '已开启' : '未开启' }}</span>
              <span class="status-label" :class="{ good: app.snapshot.sunshine.ready }">Sunshine {{ app.snapshot.sunshine.ready ? '已就绪' : app.snapshot.sunshine.running ? '准备中' : '未启动' }}</span>
            </template>
          </div>
        </div>
        <ToggleSwitch :model-value="app.snapshot.preferences.acceptControl" label="启用本机接受控制"
          :disabled="app.loading || !!acceptingChange || !native" @update:model-value="accepting" />
      </div>
      <div v-if="!app.snapshot.preferences.acceptControl" class="prepare-fields">
        <div class="assist-passwords">
          <div>
            <label for="localAssistPassword" class="form-label">连接密码</label>
            <input id="localAssistPassword" :value="localPassword" class="text-input" type="password"
              autocomplete="new-password" placeholder="首次开启时设置" @input="editConnectionPassword" />
          </div>
          <div>
            <label for="assistWebPassword" class="form-label">页面密码（可选）</label>
            <input id="assistWebPassword" :value="webPassword" class="text-input" type="password" autocomplete="new-password"
              minlength="6" maxlength="20" placeholder="6–20 位，留空复用" @input="editWebPassword" />
          </div>
        </div>
        <p class="form-note">设置连接密码后，打开右上方的开关。页面密码只用于管理组网，不会分享给对方。</p>
        <div v-if="!app.snapshot.account.authenticated" class="inline-confirm">
          <span>登录皎月连后才能读取本机访问码。</span>
          <button type="button" class="tiny-button" @click="router.push('/login')">登录皎月连<ArrowRight :size="14" /></button>
        </div>
        <FeedbackMessage v-if="app.snapshot.directAcceptance" kind="warning" message="当前已开启 IP 直连，切换前请先关闭直连。">
          <template #action><button class="tiny-button" @click="router.push('/direct')">查看直连</button></template>
        </FeedbackMessage>
      </div>
    </section>

    <section class="panel share-panel">
      <div class="panel-header-row">
        <h2>分享给对方</h2>
        <button type="button" class="primary" :disabled="!shareText" @click="copyAll">
          <Copy :size="16" />全部复制
        </button>
      </div>
      <dl class="share-details">
        <div>
          <dt>访问码</dt>
          <dd>
            <span :class="{ 'share-value': localAccessCode }" aria-label="本机访问码">{{ localAccessCode || (app.snapshot.account.authenticated ? '尚未读取' : '登录后读取访问码') }}</span>
            <button type="button" class="plain-icon" aria-label="复制访问码" title="复制访问码" :disabled="!localAccessCode" @click="copyCode"><Copy :size="16" /></button>
          </dd>
        </div>
        <div>
          <dt>连接密码</dt>
          <dd @focusout="!($event.currentTarget as HTMLElement).contains($event.relatedTarget as Node | null) && (showConnectionPassword = false)">
            <template v-if="sharingActive">
              <input :value="savedConnectionPassword" :type="showConnectionPassword ? 'text' : 'password'" class="share-password share-value"
                aria-label="当前本机连接密码" readonly :placeholder="passwordsLoading ? '读取中…' : '尚未取得'" />
              <button type="button" class="plain-icon" :aria-label="showConnectionPassword ? '隐藏当前连接密码' : '显示当前连接密码'"
                :title="showConnectionPassword ? '隐藏当前连接密码' : '显示当前连接密码'"
                :disabled="!savedConnectionPassword" @click="showConnectionPassword = !showConnectionPassword">
                <EyeOff v-if="showConnectionPassword" :size="17" /><Eye v-else :size="17" />
              </button>
            </template>
            <span v-else>开启后显示</span>
          </dd>
        </div>
        <div>
          <dt>组网地址</dt>
          <dd><span :class="{ 'share-value': localAddress }" aria-label="本机组网地址">{{ localAddress || localAddressState }}</span></dd>
        </div>
      </dl>
      <div class="panel-header-row">
        <p class="setting-detail">仅分享给信任的人。首次连接需在本机确认四位 PIN。</p>
        <button type="button" class="tiny-button" @click="router.push('/app/sunshine')">配对确认<ChevronRight :size="15" /></button>
      </div>
    </section>
    <button class="sharing-access" @click="router.push({ path: '/settings', query: { section: 'general' } })">
      <ShieldCheck :size="18" />共享权限
      <span>剪贴板{{ app.snapshot.preferences.acceptClipboard ? '已开启' : '已关闭' }} · 文件传输{{ app.snapshot.preferences.acceptFileTransfer ? '已开启' : '已关闭' }}</span>
      <ChevronRight :size="15" />
    </button>
    <AnnotationHostNotice />
  </div>

  <div v-else class="outgoing-layout">
    <form class="panel assist-connect" @submit.prevent="connect" novalidate>
      <h2>{{ route.query.viewing === '1' ? '观看对方桌面' : '输入对方的连接信息' }}</h2>
      <FeedbackMessage v-if="route.query.viewing === '1'" message="本次将以观看模式连接，只能观看，无法操作对方。" />
      <FeedbackMessage v-if="device?.credentialState === 'invalid' || app.snapshot.session.error?.reauthenticate" message="保存的连接授权已失效，请更新连接密码。" kind="warning" />
      <label class="form-label" for="peerCode">对方访问码</label>
      <input id="peerCode" v-model="code" class="text-input" inputmode="numeric" maxlength="40" required placeholder="4–32 位数字" autocomplete="off"
        :aria-invalid="invalidField === 'peerCode'" :aria-describedby="invalidField === 'peerCode' ? 'connectError' : undefined" />
      <label class="form-label" for="peerPassword">连接密码</label>
      <PasswordField id="peerPassword" v-model="password" label="连接密码" :required="!device?.credentialRef" autocomplete="off" maxlength="1024"
        :placeholder="device?.credentialRef ? '留空使用已保存的连接授权' : '对方的连接密码'"
        :aria-invalid="invalidField === 'peerPassword'" :aria-describedby="invalidField === 'peerPassword' ? 'connectError' : undefined" />
      <label class="form-label" for="peerAddress">对方组网地址</label>
      <input id="peerAddress" v-model.trim="hostAddress" class="text-input" required maxlength="253" placeholder="填写对方分享的组网地址" autocomplete="off" spellcheck="false"
        :aria-invalid="invalidField === 'peerAddress'" :aria-describedby="invalidField === 'peerAddress' ? 'connectError' : undefined" />
      <FeedbackMessage id="connectError" :message="validation" kind="error" />
      <div class="page-actions start">
        <button class="primary" type="submit" :disabled="app.busy || app.loading">
          <span v-if="app.connectionRequestPending" class="spinner" />
          {{ app.connectionRequestPending ? '正在连接…' : route.query.viewing === '1' ? '连接并观看' : '连接对方电脑' }}
          <ArrowRight v-if="!app.connectionRequestPending" :size="16" />
        </button>
      </div>
    </form>
    <aside class="outgoing-help">
      <ConnectionGraphic outgoing />
      <h2>在哪里找连接信息？</h2>
      <p>请对方在「让对方连接我」中开启接受控制，再点击「全部复制」发给你。</p>
      <p>首次连接时，将本机显示的四位 PIN 告知对方，由对方确认接入。</p>
      <button class="tiny-button" @click="router.push('/direct')"><Network :size="16" />使用 IP 直连<ChevronRight :size="14" /></button>
    </aside>
  </div>
</template>

<style scoped>
.host-layout { display: grid; gap: var(--gap); grid-template-columns: minmax(0, 1fr); }
.preparation { padding: 0; }
.host-summary {
  display: flex;
  align-items: center;
  gap: clamp(12px, 3cqw, 28px);
  padding: var(--space-5) var(--panel-padding);
  background: var(--accent-soft);
  border-radius: var(--radius-lg);
}
.host-summary:has(+ .prepare-fields) { border-radius: var(--radius-lg) var(--radius-lg) 0 0; }
.host-state { flex: 1; min-width: 0; }
.host-state h2 { font-size: 18px; }
.service-status { display: flex; align-items: center; flex-wrap: wrap; gap: 4px 20px; margin-top: 7px; font-size: var(--small); color: var(--muted); }
.prepare-fields { padding: 0 var(--panel-padding) var(--space-5); }
.assist-passwords { display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); gap: var(--gap); }
.share-panel { padding-block: 18px 12px; }
.share-details {
  display: grid;
  grid-template-columns: repeat(3, minmax(0, 1fr));
  margin-block: var(--space-5) 12px;
  padding-bottom: var(--space-5);
  border-bottom: 1px solid var(--divider);
}
.share-details > div { min-width: 0; padding-inline: var(--panel-padding); }
.share-details > div:first-child { padding-left: 0; }
.share-details > div:last-child { padding-right: 0; }
.share-details > div + div { border-left: 1px solid var(--line); }
dt { font-size: var(--small); color: var(--muted); }
dd { display: flex; align-items: center; min-height: var(--control-sm); gap: 6px; margin: 4px 0 0; color: var(--text); overflow-wrap: anywhere; }
.share-value { color: var(--ink); font: 600 clamp(16px, 2.2cqw, 20px)/1.35 var(--mono); user-select: text; }
.share-password { min-width: 0; background: transparent; width: 100%; border: 0; padding: 0; }
.sharing-access {
  display: flex; gap: 9px; align-items: center; flex-wrap: wrap; font-size: var(--small);
  padding: 9px 12px; justify-self: start; color: var(--text); border-radius: var(--radius);
}
.sharing-access span { color: var(--muted); }
.sharing-access:hover { background: var(--hover); color: var(--accent); }
.outgoing-layout { display: grid; grid-template-columns: minmax(0, 1.45fr) minmax(0, 1fr); gap: 6cqw; }
.assist-connect .primary { min-width: 148px; min-height: var(--control-lg); }
.outgoing-help { padding: var(--panel-padding) var(--panel-padding) 0 0; }
.outgoing-help h2 { margin: 22px 0 12px; }
.outgoing-help p { margin-bottom: 12px; font-size: var(--body); line-height: 1.8; color: var(--muted); }
.outgoing-help button { margin-left: -7px; }
@container content (max-width: 640px) {
  .share-details { grid-template-columns: 1fr; margin-block: 10px; padding-bottom: 10px; }
  .share-details > div { display: grid; align-items: center; grid-template-columns: 90px minmax(0, 1fr); padding-inline: 0; }
  .share-details > div + div { border: 0; }
  dd { justify-content: space-between; }
  .outgoing-layout { grid-template-columns: minmax(0, 1fr); gap: 0; }
  .outgoing-help { padding: var(--panel-padding); }
  .outgoing-help h2 { margin-top: 0; }
  .outgoing-help .connection-graphic { display: none; }
}
@container content (max-width: 490px) {
  .host-summary .connection-graphic { display: none; }
  .assist-passwords { grid-template-columns: 1fr; gap: 0; }
}
@media (max-height: 480px) {
  .host-summary { padding-block: 10px; }
  .assist-connect {
    display: grid; grid-template-columns: max-content minmax(0, 1fr);
    align-items: center; padding-block: 14px; gap: 10px 16px;
  }
  .assist-connect :is(h2, .inline-message, .page-actions) { grid-column: 1 / -1; margin: 0; }
  .assist-connect .form-label { margin: 0; }
  .assist-connect .page-actions { justify-content: flex-end; }
  .assist-connect .primary { min-height: var(--control); }
  .host-summary .connection-graphic { width: 98px; }
}
</style>
