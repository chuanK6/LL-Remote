<script setup lang="ts">
import { computed, ref } from 'vue'
import { bridge, native } from '../bridge'
import { useAppStore } from '../stores/app'
import type { AppSnapshot, VirtualDisplayStatus } from '../types'
import SettingRow from './SettingRow.vue'
import ToggleSwitch from './ToggleSwitch.vue'
import FeedbackMessage from './FeedbackMessage.vue'

const app = useAppStore()
const pending = ref<'enable' | 'restore' | null>(null)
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
const multiple = computed(() => (status.value.compatibleDeviceCount ?? 0) > 1)
const retained = computed(() => !preferences.value.virtualDisplay && status.value.driverManaged
  && status.value.llDevicePresent && status.value.deviceEnabled && status.value.compatibleDeviceCount === 1
  && !status.value.active && !status.value.recoveryPending)
const deviceSummary = computed(() => {
  const device = status.value
  if (device.compatibleDeviceCount == null) return ''
  if (multiple.value) {
    const managed = device.driverManaged ? '其中 1 个由 LL 管理。' : '无法确认 LL 设备归属。'
    return `检测到 ${device.compatibleDeviceCount} 个兼容虚拟显示设备。${managed}请核对其他软件的虚拟屏设置，LL 已暂停修改。`
  }
  if (device.driverManaged) {
    if (device.deviceEnabled) return 'LL 管理 1 个虚拟显示设备，设备已启用。'
    return 'LL 管理 1 个虚拟显示设备，当前已停用。下次开启会复用它。'
  }
  if (device.llDevicePresent) return '检测到 LL 设备，但无法核对安装记录。请以管理员权限运行，保留现有设备和配置。'
  return ''
})
const feedback = computed(() => status.value.error || lastError.value)
const statusText = computed(() => pending.value === 'restore' ? '正在检查原屏幕和采集状态…'
  : pending.value === 'enable' ? (preferences.value.virtualDisplay ? '正在关闭虚拟显示器…' : '正在准备虚拟显示器…')
  : retained.value ? '本版未开启 · 检测到之前启用的设备'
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
    <SettingRow label="虚拟显示器" detail="要在远控中关闭或开启实体显示器，须先在被控电脑开启此项。首次开启会自动准备内置驱动。其他屏幕有输出时，可直接关闭或重新开启此项。">
      <ToggleSwitch :model-value="preferences.virtualDisplay" label="虚拟显示器"
        :disabled="!native || working || multiple || (!preferences.virtualDisplay && foreignDisplay)"
        @update:model-value="setEnabled" />
    </SettingRow>
    <SettingRow label="显示缩放" detail="沿用原系统的显示缩放倍率，例如 125%、150%；Windows 未确认应用时会显示提示。">
      <span class="value-text" aria-label="虚拟屏显示缩放">{{ scaleText }}</span>
    </SettingRow>
    <SettingRow label="虚拟屏画质" detail="无需单独配置。关屏后沿用最近的实体屏参数；超出支持范围或无法读取时使用兼容配置。">
      <span class="value-text" aria-label="虚拟屏自动画质">{{ modeText }}</span>
    </SettingRow>
    <p class="setting-detail usage-hint" role="status" aria-label="虚拟显示器状态">{{ statusText }}</p>
    <p v-if="deviceSummary" class="setting-detail usage-hint" aria-label="虚拟显示设备">{{ deviceSummary }}</p>
    <p v-if="status.driverManaged && status.compatibleDeviceCount === 1" class="setting-detail usage-hint" aria-label="虚拟屏重启设置">
      {{ status.bootDisabled === true ? '已确认 Windows 重启时禁用此设备的设置。LL 可按需重新启用。' : '未确认重启时禁用。请先确认实体屏已正常显示，再重启电脑。' }}
    </p>
    <SettingRow v-if="retained" label="恢复原屏幕" detail="有其他屏幕输出时，LL 会停用之前的虚拟设备，保留当前桌面和驱动。">
      <button type="button" class="secondary" :disabled="!native || working || locked || app.snapshot.sunshine.running"
        @click="perform('restore', bridge.restoreRetainedDisplay)">切回实体屏</button>
    </SettingRow>
    <p v-if="preferences.virtualDisplay && app.snapshot.sunshine.running && app.snapshot.sunshine.compatibilityEncoder" class="setting-detail usage-hint">
      本次接受控制优先使用 H.264 软件编码。若 CPU 占用较高，可降低串流帧率。同显卡切屏成功后，下次接受控制恢复硬件优先。
    </p>
    <p v-if="status.active" class="setting-detail usage-hint">{{ status.status }}</p>
    <FeedbackMessage v-if="feedback" kind="error" :message="feedback" />
    <p v-if="preferences.virtualDisplay && !preferences.preventSleep" class="setting-detail usage-hint">电脑休眠后无法远控，建议开启“防止电脑自动休眠”。</p>
    <p v-else-if="foreignDisplay && !deviceSummary && !preferences.virtualDisplay" class="setting-detail usage-hint">检测到其他软件的虚拟显示组件，暂时无法开启。</p>
    <p v-else-if="!native" class="setting-detail usage-hint">请在 Windows 桌面程序中设置虚拟显示器。</p>
  </div>
</template>

<style scoped>
.usage-hint { margin: 6px 0; }
.usage-hint[role="status"] { background: var(--subtle); border-radius: var(--radius); padding: 10px 12px; color: var(--text); }
</style>
