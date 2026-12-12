<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { bridge, native } from '../bridge'
import { useAppStore } from '../stores/app'
import type { AppSnapshot, VirtualDisplayStatus } from '../types'
import SettingRow from './SettingRow.vue'
import ToggleSwitch from './ToggleSwitch.vue'
import FeedbackMessage from './FeedbackMessage.vue'

const app = useAppStore()
const pending = ref<'enable' | 'settings' | null>(null)
const lastError = ref<string | null>(null)
const resolution = ref('1920x1080')
const refreshRate = ref(60)
const preferences = computed(() => app.snapshot.preferences)
const status = computed<VirtualDisplayStatus>(() => app.snapshot.virtualDisplay ?? {
  driverInstalled: false, driverManaged: false, active: false, recoveryPending: false,
  status: '', error: null,
  width: preferences.value.virtualDisplayWidth, height: preferences.value.virtualDisplayHeight,
  refreshRate: preferences.value.virtualDisplayRefreshRate,
})
const working = computed(() => app.loading || pending.value !== null)
const accepting = computed(() => preferences.value.acceptControl || app.snapshot.account.serverRunning || !!app.snapshot.directAcceptance)
const locked = computed(() => accepting.value || app.busy)
const foreignDisplay = computed(() => status.value.driverInstalled && !status.value.driverManaged)
const feedback = computed(() => status.value.error || lastError.value)
const canFinishDisable = computed(() => preferences.value.virtualDisplay && (status.value.recoveryPending || !!feedback.value)
  && !app.snapshot.sunshine.running && !app.busy)
const statusText = computed(() => pending.value === 'enable' ? '正在准备虚拟显示器…'
  : status.value.active ? '正在使用虚拟屏'
    : preferences.value.virtualDisplay ? '已开启 · 实体屏优先，虚拟屏备用' : '尚未开启')
const dirty = computed(() => resolution.value !== `${preferences.value.virtualDisplayWidth}x${preferences.value.virtualDisplayHeight}`
  || refreshRate.value !== preferences.value.virtualDisplayRefreshRate)
const options = computed(() => {
  const [width, height] = resolution.value.split('x').map(Number)
  return { width: width!, height: height!, refreshRate: refreshRate.value }
})

watch(() => [preferences.value.virtualDisplayWidth, preferences.value.virtualDisplayHeight, preferences.value.virtualDisplayRefreshRate], () => {
  resolution.value = `${preferences.value.virtualDisplayWidth}x${preferences.value.virtualDisplayHeight}`
  refreshRate.value = preferences.value.virtualDisplayRefreshRate
}, { immediate: true })

async function perform(action: NonNullable<typeof pending.value>, operation: () => Promise<AppSnapshot>) {
  if (working.value) return
  pending.value = action
  try {
    await app.saveSetting(operation)
    lastError.value = app.error?.message ?? null
  } finally {
    pending.value = null
  }
}

function setEnabled(enabled: boolean) {
  return perform('enable', () => bridge.setVirtualDisplay({ enabled, ...options.value }))
}

function applySettings() {
  return perform('settings', () => bridge.setVirtualDisplay({ enabled: preferences.value.virtualDisplay, ...options.value }))
}
</script>

<template>
  <div class="virtual-display-settings">
    <SettingRow label="虚拟显示器" detail="在被控电脑开启，首次开启自动准备内置虚拟屏。实体屏可用时按原方式连接；检测到显示关闭或输出不可用时切到虚拟屏。电脑本身需要保持运行。">
      <ToggleSwitch :model-value="preferences.virtualDisplay" label="虚拟显示器"
        :disabled="!native || working || (locked && !canFinishDisable) || (!preferences.virtualDisplay && foreignDisplay)"
        @update:model-value="setEnabled" />
    </SettingRow>
    <SettingRow label="虚拟屏画质" detail="设置虚拟屏的分辨率与刷新率。">
      <select v-model="resolution" aria-label="虚拟屏分辨率" class="narrow-select" :disabled="!native || working || locked">
        <option value="1920x1080">1920 × 1080</option>
        <option value="2560x1440">2560 × 1440</option>
      </select>
      <select v-model.number="refreshRate" aria-label="虚拟屏刷新率" class="refresh-select" :disabled="!native || working || locked">
        <option :value="30">30 Hz</option>
        <option :value="60">60 Hz</option>
      </select>
      <button type="button" class="tiny-button" :disabled="!native || working || locked || !dirty" @click="applySettings">应用设置</button>
    </SettingRow>
    <p class="setting-detail usage-hint" role="status" aria-label="虚拟显示器状态">{{ statusText }}</p>
    <FeedbackMessage v-if="feedback" kind="error" :message="feedback" />
    <p v-if="locked" class="setting-detail usage-hint">请先停止本机接受控制并结束当前远控，再调整虚拟显示器。</p>
    <p v-else-if="foreignDisplay && !preferences.virtualDisplay" class="setting-detail usage-hint">检测到其他软件的虚拟显示组件，暂时无法开启。</p>
    <p v-else-if="!native" class="setting-detail usage-hint">请在 Windows 桌面程序中设置虚拟显示器。</p>
  </div>
</template>

<style scoped>
.refresh-select { min-width: 90px; }
.usage-hint { margin: 10px 0 0; }
</style>
