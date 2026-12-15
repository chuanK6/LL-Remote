<script setup lang="ts">
import { computed, ref } from 'vue'
import { useRoute } from 'vue-router'
import { RefreshCw } from 'lucide-vue-next'
import { deviceName, sourceLabel } from '../domain'
import { useAppStore } from '../stores/app'
import SavedDeviceList from '../components/SavedDeviceList.vue'

const app = useAppStore()
const route = useRoute()
const query = ref(typeof route.query.search === 'string' ? route.query.search : '')
const devices = computed(() => app.snapshot.devices
  .filter(device => device.favorite
    && `${deviceName(device)} ${device.note} ${device.peerCode || ''}`.toLowerCase().includes(query.value.trim().toLowerCase()))
  .sort((left, right) => (Date.parse(right.lastConnectedAt || '') || 0) - (Date.parse(left.lastConnectedAt || '') || 0)))
const cards = computed(() => devices.value.map(device => ({
  id: device.id, device, connectedAt: device.lastConnectedAt,
  method: device.accountOnline ? '同账号设备' : sourceLabel(device.source), peerCode: device.peerCode,
  to: { name: 'favorite-device', params: { id: device.id }, query: query.value ? { search: query.value } : {} },
})))
</script>

<template>
  <SavedDeviceList v-model="query" favorites :items="cards" :disabled="app.loading || app.busy" @delete="app.deleteSavedDevice">
    <button class="secondary" :disabled="app.loading" @click="app.refresh">
      <RefreshCw :size="15" :class="{ spinning: app.loading }" />刷新
    </button>
  </SavedDeviceList>
</template>
