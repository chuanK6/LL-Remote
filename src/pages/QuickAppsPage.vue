<script setup lang="ts">
import { computed, ref } from 'vue'
import { ArrowLeft, RefreshCw, SearchX } from 'lucide-vue-next'
import { useRoute, useRouter } from 'vue-router'
import { bridge } from '../bridge'
import { useAppStore } from '../stores/app'
import PageHeading from '../components/PageHeading.vue'
import EmptyState from '../components/EmptyState.vue'
import SaveStatus from '../components/SaveStatus.vue'
import SearchField from '../components/SearchField.vue'
import { deviceName } from '../domain'
const app = useAppStore()
const route = useRoute()
const router = useRouter()
const search = ref('')
const refreshing = ref(false)
const device = computed(() => app.snapshot.devices.find(d => d.id === route.params.id))
const visible = computed(() => device.value?.apps.filter(entry => entry.name.toLowerCase().includes(search.value.trim().toLowerCase())) || [])
async function refresh() {
  const id = device.value?.id
  if (!id || app.loading) return
  refreshing.value = true
  const result = await app.run(() => bridge.refreshApps(id))
  refreshing.value = false
  if (result) { app.apply(result); app.tell('应用列表已刷新。') }
}
function change(name: string, enabled: boolean) {
  const current = device.value
  if (!current) return
  const apps = enabled ? [...current.quickApps, name] : current.quickApps.filter(app => app !== name)
  return app.saveSetting(() => bridge.saveQuickApps(current.id, apps))
}
</script>
<template>
  <button v-if="device" class="tiny-button back" @click="router.push('/device/' + device.id)"><ArrowLeft :size="15" />返回设备</button>
  <PageHeading title="添加快速启动" :description="device ? '在「' + deviceName(device) + '」的详情页显示选中的应用。' : '设备不存在或已被移除。'">
    <SaveStatus v-if="device" />
  </PageHeading>
  <section v-if="device" class="page-section">
    <div class="panel-header-row">
      <h2>已发布应用</h2>
      <button class="secondary" :disabled="app.loading" @click="refresh">
        <RefreshCw :class="{ spinning: refreshing }" :size="15" />{{ refreshing ? '正在刷新…' : '刷新应用' }}
      </button>
    </div>
    <SearchField v-if="device.apps.length > 8 || search" v-model="search" label="搜索应用" placeholder="搜索应用名称" />
    <div v-for="application in visible" :key="application.id" class="setting-row">
      <label class="checkbox-row">
        <input type="checkbox" :checked="device.quickApps.includes(application.name)" :disabled="app.loading"
          @click.prevent="change(application.name, !device.quickApps.includes(application.name))" />
        <span>{{ application.name }}</span>
      </label>
    </div>
    <EmptyState v-if="!visible.length" :icon="SearchX" :title="search ? '没有匹配的应用' : '尚未读取应用'"
      :detail="search ? '试试其他名称。' : '完成配对并连接后，可以刷新应用列表。'" />
  </section>
  <button v-else class="secondary" @click="router.push('/assist')">开始协助</button>
</template>
<style scoped>
.back { margin: -6px 0 10px -8px; }
.panel-header-row { margin-bottom: 10px; }
.setting-row { padding-block: 6px; }
.checkbox-row { width: 100%; overflow-wrap: anywhere; }
.checkbox-row span { min-width: 0; }
</style>
