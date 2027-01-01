<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref } from 'vue'
import { RefreshCw } from 'lucide-vue-next'
import { bridge, native } from '../bridge'
import type { AudioOutputs } from '../types'
import SettingRow from './SettingRow.vue'
import SelectValue from './SelectValue'

const props = defineProps<{ modelValue: string; disabled: boolean }>()
defineEmits<{ 'update:modelValue': [value: string] }>()
const outputs = ref<AudioOutputs>({ devices: [], defaultDevice: null })
const loading = ref(false)
const failed = ref(false)
const missing = computed(() => !!props.modelValue && !outputs.value.devices.includes(props.modelValue))
const systemDefault = computed(() => outputs.value.defaultDevice ? '系统默认设备 · ' + outputs.value.defaultDevice : '系统默认设备')
const detail = computed(() => {
  if (!native) return '桌面版会自动读取本机音频设备。'
  if (loading.value) return '正在读取本机音频设备…'
  if (failed.value) return '读取失败，请刷新重试。'
  if (missing.value) return '未检测到已选设备，请重新连接或选择其他设备。'
  if (!outputs.value.devices.length && !outputs.value.defaultDevice) return '未检测到输出设备，连接后可刷新。'
  return '下次连接生效。'
})
let refreshTimer: ReturnType<typeof setTimeout> | undefined
let pending = false
let active = false
async function refresh() {
  if (!active) return
  if (loading.value) { pending = true; return }
  loading.value = true
  try {
    outputs.value = await bridge.audioOutputs()
    failed.value = false
  } catch {
    failed.value = true
  } finally {
    loading.value = false
    if (pending) { pending = false; void refresh() }
  }
}
function scheduleRefresh() {
  clearTimeout(refreshTimer)
  refreshTimer = setTimeout(refresh, 300)
}
onMounted(() => {
  if (!native) return
  active = true
  void refresh()
  window.addEventListener('focus', scheduleRefresh)
  navigator.mediaDevices?.addEventListener('devicechange', scheduleRefresh)
})
onBeforeUnmount(() => {
  active = false
  clearTimeout(refreshTimer)
  window.removeEventListener('focus', scheduleRefresh)
  navigator.mediaDevices?.removeEventListener('devicechange', scheduleRefresh)
})
</script>

<template>
  <SettingRow class="audio-output" label="本机输出设备" :detail="detail">
    <select :value="modelValue" :title="modelValue || systemDefault" aria-label="音频输出设备" :disabled="disabled || !native"
      @change="$emit('update:modelValue', ($event.target as HTMLSelectElement).value)">
      <SelectValue />
      <option value="">{{ systemDefault }}</option>
      <option v-if="missing" :value="modelValue" disabled>{{ modelValue }}（已保存）</option>
      <option v-for="name in outputs.devices" :key="name" :value="name">{{ name }}</option>
    </select>
    <button class="plain-icon" type="button" :disabled="!native || loading" title="刷新输出设备" aria-label="刷新输出设备" @click="refresh">
      <RefreshCw :size="15" :class="{ spinning: loading }" />
    </button>
  </SettingRow>
</template>

<style scoped>
.audio-output { flex-direction: column; align-items: stretch; }
.audio-output :deep(.setting-control) { max-width: 100%; flex-wrap: nowrap; }
.audio-output select { flex: 1; }
</style>
