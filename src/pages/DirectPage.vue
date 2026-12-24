<script setup lang="ts">
import { computed, onMounted, ref } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { bridge, native } from '../bridge'
import { deviceName, normalizeError } from '../domain'
import { useAppStore } from '../stores/app'
import type { DirectAccess } from '../types'
import { ArrowRight, Copy, MonitorDown, MonitorUp, RefreshCw } from 'lucide-vue-next'
import ConfirmDialog from '../components/ConfirmDialog.vue'
import FeedbackMessage from '../components/FeedbackMessage.vue'
import PageHeading from '../components/PageHeading.vue'
import AnnotationHostNotice from '../components/AnnotationHostNotice.vue'
import SelectValue from '../components/SelectValue'

const app = useAppStore()
const route = useRoute()
const router = useRouter()
const device = computed(() => app.snapshot.devices.find(item => (item.source === 'direct' || item.directAddress) && item.id === route.query.device))
const target = ref(device.value?.directAddress || device.value?.address || '')
const access = ref<DirectAccess>('lan')
const localAddress = ref('')
const addresses = ref<string[]>([])
const confirmingPublic = ref(false)
const updating = ref(false)
const readingAddresses = ref(false)
const addressError = ref('')
const accepting = computed(() => app.snapshot.directAcceptance)
const vpnAccepting = computed(() => app.snapshot.preferences.acceptControl || app.snapshot.account.serverRunning)
const port = computed(() => accepting.value?.port ?? app.snapshot.sunshine.port - 1)
const endpoint = computed(() => {
  const address = accepting.value?.address
  if (!address) return ''
  if (port.value === 47989) return address
  return `${address.includes(':') ? '[' + address + ']' : address}:${port.value}`
})

async function readAddresses() {
  if (!native || readingAddresses.value) return
  readingAddresses.value = true
  addressError.value = ''
  try {
    const available = await bridge.directAddresses()
    addresses.value = available.sort((left, right) => Number(left.includes(':')) - Number(right.includes(':')))
    if (!available.includes(localAddress.value)) localAddress.value = available[0] || ''
    if (!available.length) addressError.value = '未找到可用的本机网卡地址。'
  } catch (error) {
    addressError.value = normalizeError(error).message
  } finally {
    readingAddresses.value = false
  }
}

async function connect() {
  const address = target.value.trim()
  if (!address) return
  await app.connect({ direct: true, deviceId: device.value?.id, address, app: 'Desktop', ...(route.query.viewing === '1' ? { viewing: true } : {}) })
}

async function setAccepting() {
  if (app.loading || updating.value) return
  if (confirmingPublic.value && (accepting.value || !localAddress.value || vpnAccepting.value)) {
    confirmingPublic.value = false
    return
  }
  updating.value = true
  const snapshot = await app.run(() => accepting.value
    ? bridge.setDirectAcceptance(null, null)
    : bridge.setDirectAcceptance(access.value, localAddress.value))
  updating.value = false
  confirmingPublic.value = false
  if (snapshot) {
    app.apply(snapshot)
    app.tell(snapshot.directAcceptance ? '本机已开启直连。' : '本机已关闭直连。')
  }
  if (app.error?.code === 'SUNSHINE_ACCOUNT_REQUIRED') await router.push({ path: '/setup', query: { from: 'direct' } })
}

async function copyAddress() {
  try {
    await navigator.clipboard.writeText(endpoint.value)
    app.tell('直连地址已复制。')
  } catch {
    app.tell('无法访问剪贴板，请手动复制直连地址。')
  }
}

onMounted(readAddresses)
</script>

<template>
  <PageHeading title="IP 直连" description="通过局域网或公网 IP 连接，不需要皎月连组网。" />
  <div class="direct-layout">
    <form class="panel direct-target" @submit.prevent="connect">
      <h2 class="panel-title"><MonitorUp :size="19" />{{ device ? '连接 ' + deviceName(device) : '连接对方电脑' }}</h2>
      <FeedbackMessage v-if="route.query.viewing === '1'" message="本次将以观看模式连接，只能观看，无法操作对方。" />
      <label class="form-label" for="direct-target">被控电脑地址</label>
      <div class="direct-row">
        <input id="direct-target" v-model="target" type="text" class="text-input" autocomplete="off" spellcheck="false"
          maxlength="80" placeholder="局域网或公网 IP，可带端口" required aria-describedby="addressHelp" />
        <button type="submit" class="primary" :disabled="!native || app.busy || app.loading || !target.trim()">
          <span v-if="app.connectionRequestPending" class="spinner" />
          {{ app.connectionRequestPending ? '正在连接…' : route.query.viewing === '1' ? '连接并观看' : '连接' }}<ArrowRight :size="16" />
        </button>
      </div>
      <p id="addressHelp" class="form-note">IPv4 示例 <code>192.168.1.20:47989</code>。IPv6 带端口时使用方括号，如 <code>[2001:db8::20]:47989</code>。</p>
    </form>

    <section class="panel">
      <div class="panel-header-row">
        <h2 class="panel-title"><MonitorDown :size="19" />本机接受直连</h2>
        <span class="status-label" :class="{ good: accepting }">
          {{ accepting ? (accepting.access === 'lan' ? '局域网直连已开启' : '公网直连已开启') : '未开启' }}
        </span>
      </div>
      <div v-if="accepting" class="setting-row active-address">
        <div>
          <span class="setting-detail">{{ accepting.access === 'lan' ? '给对方的直连地址' : '路由器转发目标' }}</span>
          <p class="path-text">{{ endpoint }}</p>
        </div>
        <div class="setting-control">
          <button class="secondary" @click="copyAddress"><Copy :size="15" />复制地址</button>
          <button class="secondary" :disabled="app.loading" @click="setAccepting">{{ updating ? '正在关闭…' : '关闭直连' }}</button>
        </div>
      </div>
      <template v-else>
        <FeedbackMessage v-if="vpnAccepting" kind="warning" message="请先在「开始协助」关闭皎月连接受控制。">
          <template #action><button class="tiny-button" @click="router.push('/assist')">前往协助</button></template>
        </FeedbackMessage>
        <div class="accept-fields">
          <div>
            <label class="form-label" for="direct-access">访问范围</label>
            <select id="direct-access" v-model="access" :disabled="updating"><option value="lan">局域网</option><option value="internet">公网</option></select>
          </div>
          <div>
            <label class="form-label" for="direct-address">本机网卡地址</label>
            <div class="direct-row">
              <select id="direct-address" v-model="localAddress" :disabled="readingAddresses || updating || !native">
                <SelectValue />
                <option value="" disabled>{{ readingAddresses ? '正在读取…' : '请选择地址' }}</option>
                <option v-for="address in addresses" :key="address" :value="address">{{ address }}</option>
              </select>
              <button class="secondary" :disabled="!native || updating || readingAddresses" @click="readAddresses">
                <RefreshCw :size="15" :class="{ spinning: readingAddresses }" />刷新地址
              </button>
            </div>
          </div>
          <button class="primary" :disabled="!native || app.loading || readingAddresses || vpnAccepting || !localAddress"
            @click="access === 'internet' ? confirmingPublic = true : setAccepting()">
            {{ updating ? '正在开启…' : '开启直连' }}
          </button>
        </div>
        <FeedbackMessage v-if="addressError" kind="warning" :message="addressError" />
      </template>
      <div v-if="(accepting?.access || access) === 'internet'" class="direct-help">
        <p>控制端填写被控端的公网 IP。路由器持有公网 IPv4 时，将以下端口转发到所选本机地址。</p>
        <p><code>TCP {{ port - 5 }}、{{ port }}、{{ port + 21 }}</code></p>
        <p><code>UDP {{ port + 9 }}、{{ port + 10 }}、{{ port + 11 }}、{{ port + 13 }}</code></p>
        <p>标注、隐私屏、剪贴板和文件传输还需 TCP {{ port + 31 }}。Sunshine 管理端口 {{ port + 1 }} 请留在本机。</p>
      </div>
      <p v-else class="direct-help">双方接入同一局域网后，对方可以使用这里的本机地址连接。首次连接需要在本机确认 PIN。</p>
    </section>
    <AnnotationHostNotice />
  </div>
  <ConfirmDialog v-if="confirmingPublic" title="开启公网直连？" confirm="开启公网直连" :busy="updating"
    :disabled="app.loading || vpnAccepting || !!accepting" @confirm="setAccepting" @cancel="confirmingPublic = false">
    直连服务将允许来自公网的连接请求。请确认本机地址 {{ localAddress }}，只与信任的设备配对。仅在同一网络使用时可选择局域网。
  </ConfirmDialog>
</template>

<style scoped>
.direct-layout { display: grid; gap: var(--gap); grid-template-columns: minmax(0, 1fr); }
.direct-row { display: flex; align-items: center; gap: 10px; }
.direct-row > :is(input, select) { flex: 1; }
.direct-target .primary { min-width: 106px; }
.active-address { flex-wrap: wrap; }
.active-address .setting-control { max-width: none; }
.active-address .path-text { margin-top: 4px; font-size: var(--subtitle); }
.accept-fields {
  display: grid;
  grid-template-columns: minmax(112px, 1fr) minmax(0, 3fr) auto;
  align-items: end;
  gap: var(--space-3);
}
.accept-fields select { width: 100%; }
.direct-help {
  margin-top: 16px; padding-top: 14px; border-top: 1px solid var(--divider);
  font-size: var(--small); color: var(--muted);
}
.direct-help p + p { margin-top: 5px; }
.direct-help code { color: var(--text); }
@container content (max-width: 550px) {
  .accept-fields { grid-template-columns: 120px minmax(0, 1fr); }
  .accept-fields > button { grid-column: 1 / -1; justify-self: end; }
}
@container content (max-width: 430px) {
  .accept-fields { grid-template-columns: minmax(0, 1fr); gap: 0; }
  .accept-fields > button { margin-top: 12px; }
}
</style>
