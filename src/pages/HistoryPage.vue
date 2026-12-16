<script setup lang="ts">
import { computed, ref } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { X } from 'lucide-vue-next'
import { deviceName, sourceLabel } from '../domain'
import { useAppStore } from '../stores/app'
import type { Device, HistoryEntry } from '../types'
import SavedDeviceList from '../components/SavedDeviceList.vue'

type RecordCard = HistoryEntry & { device: Device; savedOnly: boolean }
const app = useAppStore()
const route = useRoute()
const router = useRouter()
const query = ref(typeof route.query.search === 'string' ? route.query.search : '')
const filterId = computed(() => typeof route.query.device === 'string' ? route.query.device : null)
const filteredDevice = computed(() => app.snapshot.devices.find(device => device.id === filterId.value))

function recordName(entry: RecordCard): string {
  return entry.device ? deviceName(entry.device) : entry.peerCode ? `识别码 ${entry.peerCode}` : '历史设备'
}

const records = computed(() => {
  const devices = new Map(app.snapshot.devices.map(device => [device.id, device]))
  const recordedIds = new Set(app.snapshot.history.map(entry => entry.deviceId))
  const entries: RecordCard[] = app.snapshot.history.flatMap(entry => {
    const device = entry.deviceId ? devices.get(entry.deviceId) : null
    return device ? [{ ...entry, device, savedOnly: false }] : []
  })
  // Keep older saved connections even when they have no detailed history/time.
  for (const device of app.snapshot.devices) {
    if (app.snapshot.history.length >= 60) break
    if (recordedIds.has(device.id) || device.historyFallbackHidden || (!device.lastConnectedAt && device.source === 'account')) continue
    entries.push({
      id: `saved-${device.id}`, deviceId: device.id, device,
      peerCode: device.peerCode, connectedAt: device.lastConnectedAt || '',
      method: sourceLabel(device.source), result: 'saved', errorCode: null, savedOnly: true,
    })
  }
  const search = query.value.trim().toLowerCase()
  return entries
    .sort((left, right) => Number(left.savedOnly) - Number(right.savedOnly)
      || (Date.parse(right.connectedAt) || 0) - (Date.parse(left.connectedAt) || 0))
    .slice(0, 60)
    .filter(entry => (!filterId.value || entry.deviceId === filterId.value)
      && `${recordName(entry)} ${entry.device?.note || ''} ${entry.peerCode || ''}`.toLowerCase().includes(search))
})
const cards = computed(() => records.value.map(entry => ({ ...entry, to: detailRoute(entry) })))

function detailRoute(entry: RecordCard) {
  return {
    name: entry.savedOnly ? 'saved-history-device' : 'history-device',
    params: { id: entry.savedOnly ? entry.deviceId! : entry.id },
    query: { ...(filterId.value ? { device: filterId.value } : {}), ...(query.value ? { search: query.value } : {}) },
  }
}
</script>

<template>
  <SavedDeviceList v-model="query" :items="cards" :disabled="app.loading" @delete="app.deleteHistoryEntry">
    <button v-if="filterId" class="secondary filter" aria-label="全部连接记录"
      :title="filteredDevice ? deviceName(filteredDevice) + ' · 清除设备筛选' : '清除设备筛选'"
      @click="router.push({ path: '/history', query: query ? { search: query } : {} })">
      <span class="truncate">{{ filteredDevice ? deviceName(filteredDevice) : '已筛选设备' }}</span><X :size="15" />
    </button>
  </SavedDeviceList>
</template>

<style scoped>
.filter { max-width: min(280px, 100%); }
</style>
