<script setup lang="ts">
import { computed, ref } from 'vue'
import { bridge, native } from '../bridge'
import { useAppStore } from '../stores/app'
import type { AppSnapshot, VirtualDisplayStatus } from '../types'
import SettingRow from './SettingRow.vue'
import ToggleSwitch from './ToggleSwitch.vue'
import FeedbackMessage from './FeedbackMessage.vue'

const app = useAppStore()
const pending = ref<'enable' | 'settings' | null>(null)
const lastError = ref<string | null>(null)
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
const modeText = computed(() => status.value.active
  ? `${status.value.width} × ${status.value.height} · ${status.value.refreshRate} Hz`
  : '自动沿用实体屏的分辨率与刷新率')
const scaleText = computed(() => status.value.active
  ? status.value.scalePercent ? `${status.value.scalePercent}%` : '缩放倍率尚未确认'
  : '自动沿用实体屏的 Windows 缩放倍率')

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
  return perform('enable', () => bridge.setVirtualDisplay({ enabled, width: 1920, height: 1080, refreshRate: 60 }))
}
</script>

<template>
  <div class="virtual-display-settings">
    <SettingRow label="虚拟显示器" detail="在被控电脑开启，首次开启自动准备内置驱动。连接时若 Windows 已报告熄屏，直接准备虚拟屏。实体屏亮着且可用时继续使用实体屏。电脑本身需要保持运行。">
      <ToggleSwitch :model-value="preferences.virtualDisplay" label="虚拟显示器"
        :disabled="!native || working || (locked && !canFinishDisable) || (!preferences.virtualDisplay && foreignDisplay)"
        @update:model-value="setEnabled" />
    </SettingRow>
    <SettingRow label="显示缩放" detail="沿用原系统的显示缩放倍率，例如 125%、150%；Windows 未确认应用时会显示提示。">
      <span class="value-text" aria-label="虚拟屏显示缩放">{{ scaleText }}</span>
    </SettingRow>
    <SettingRow label="虚拟屏画质" detail="无需单独配置。关屏后沿用最近的实体屏参数；超出支持范围或无法读取时使用兼容配置。">
      <span class="value-text" aria-label="虚拟屏自动画质">{{ modeText }}</span>
    </SettingRow>
    <p class="setting-detail usage-hint" role="status" aria-label="虚拟显示器状态">{{ statusText }}</p>
    <p v-if="status.active" class="setting-detail usage-hint">{{ status.status }}</p>
    <FeedbackMessage v-if="feedback" kind="error" :message="feedback" />
    <p v-if="locked" class="setting-detail usage-hint">请先停止本机接受控制并结束当前远控，再调整虚拟显示器。</p>
    <p v-else-if="foreignDisplay && !preferences.virtualDisplay" class="setting-detail usage-hint">检测到其他软件的虚拟显示组件，暂时无法开启。</p>
    <p v-else-if="!native" class="setting-detail usage-hint">请在 Windows 桌面程序中设置虚拟显示器。</p>
  </div>
</template>

<style scoped>
.usage-hint { margin: 6px 0; }
.usage-hint[role="status"] { background: var(--subtle); border-radius: var(--radius); padding: 10px 12px; color: var(--text); }
</style>
