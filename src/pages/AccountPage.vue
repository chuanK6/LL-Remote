<script setup lang="ts">
import { computed, ref } from 'vue'
import { CalendarCheck, RefreshCw, UserRound } from 'lucide-vue-next'
import { useRouter } from 'vue-router'
import { bridge, native } from '../bridge'
import { formatTime, maskAccount } from '../domain'
import { useAppStore } from '../stores/app'
import PageHeading from '../components/PageHeading.vue'
import SettingRow from '../components/SettingRow.vue'
import ConfirmDialog from '../components/ConfirmDialog.vue'

const app = useAppStore()
const router = useRouter()
const confirmingLogout = ref(false)
const refreshing = ref(false)
const remaining = computed(() => {
  if (!app.signinAccount) return '—'
  if (!app.signinLoaded && native) return '读取中…'
  if (!app.signinStatus?.expiresAt || !Number.isFinite(Date.parse(app.signinStatus.expiresAt))) return '暂无法读取'
  return Math.floor(app.serviceMinutes / 60) + ' 小时 ' + app.serviceMinutes % 60 + ' 分钟'
})
async function logout() {
  if (app.busy || app.loading) return
  confirmingLogout.value = false
  const result = await app.run(() => bridge.logout())
  if (result) { app.apply(result); await router.push('/login') }
}
async function refreshAccount() {
  if (refreshing.value) return
  refreshing.value = true
  try {
    await app.refresh()
    if (native) await app.refreshSigninStatus()
    if (!app.error) app.tell('账号信息已刷新。')
  } finally { refreshing.value = false }
}
</script>

<template>
  <PageHeading title="皎月连账号">
    <button class="secondary" :disabled="app.loading || refreshing" @click="refreshAccount">
      <RefreshCw :size="15" :class="{ spinning: refreshing }" />{{ refreshing ? '正在刷新…' : '刷新时长' }}
    </button>
  </PageHeading>
  <div class="account-layout">
    <section class="panel identity">
      <span class="account-icon"><UserRound :size="24" /></span>
      <div>
        <h2>{{ maskAccount(app.snapshot.account.username) || '尚未登录' }}</h2>
        <span class="status-label" :class="{ good: app.snapshot.account.authenticated }">{{ app.snapshot.account.authenticated ? '已登录' : '未登录' }}</span>
      </div>
      <button v-if="!app.snapshot.account.authenticated" class="primary" @click="router.push('/login')">登录皎月连</button>
      <button v-else class="secondary" :disabled="app.loading" @click="confirmingLogout = true">退出登录</button>
    </section>
    <section class="panel">
      <div class="panel-header-row">
        <div>
          <h2>剩余服务时长</h2>
          <p class="account-time" :class="{ zero: app.signinStatus?.expiresAt && app.serviceMinutes === 0 }">{{ remaining }}</p>
        </div>
        <button class="secondary" :data-signin="app.signinAvailability" @click="app.openSignin"><CalendarCheck :size="16" />签到</button>
      </div>
      <p class="setting-detail">
        {{ app.signinStatus?.expiresAt ? '根据系统时间与官网服务到期时间计算。' : app.signinAccount ? '请打开签到页读取官网服务到期时间。' : '登录后查看此账号的服务时长。' }}
        如需验证，请按签到窗口的提示操作。
      </p>
      <SettingRow label="更新时间"><span class="value-text">{{ formatTime(app.snapshot.account.updatedAt) }}</span></SettingRow>
      <SettingRow v-if="app.signinStatus?.expiresAt" label="服务到期时间">
        <span class="value-text">{{ formatTime(app.signinStatus.expiresAt) }}</span>
      </SettingRow>
      <SettingRow v-if="app.signinStatus?.availableAt" label="官网下次可签到时间">
        <span class="value-text">{{ formatTime(app.signinStatus.availableAt) }}</span>
      </SettingRow>
    </section>
  </div>
  <ConfirmDialog v-if="confirmingLogout" title="退出皎月连账号？" confirm="确认退出" :disabled="app.loading || app.busy"
    @cancel="confirmingLogout = false" @confirm="logout">
    退出登录会清除 LL 保存的账号登录凭据。设备记录会按账号保留。{{ app.busy ? '请先结束当前连接。' : '' }}
  </ConfirmDialog>
</template>

<style scoped>
.account-layout { display: grid; gap: var(--gap); grid-template-columns: minmax(0, 1fr); }
.identity { display: flex; flex-wrap: wrap; align-items: center; gap: 14px; }
.identity > div { flex: 1 1 180px; min-width: 0; }
.account-icon { display: grid; place-items: center; width: 48px; height: 48px; border-radius: 50%; color: var(--accent); background: var(--accent-soft); }
.account-time { font-size: 23px; font-weight: var(--strong); margin-block: 10px 4px; font-variant-numeric: tabular-nums; }
.account-time.zero { color: var(--warning); }
.setting-detail { padding-bottom: 18px; border-bottom: 1px solid var(--divider); }
.setting-row:last-child { padding-bottom: 0; }
</style>
