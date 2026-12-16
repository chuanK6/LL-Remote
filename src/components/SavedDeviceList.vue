<script setup lang="ts">
import { computed, nextTick, onMounted, ref, watch } from 'vue'
import { onBeforeRouteLeave, useRouter, type RouteLocationRaw } from 'vue-router'
import { ChevronRight, Clock3, History, SearchX, Star, Trash2 } from 'lucide-vue-next'
import { useAppStore } from '../stores/app'
import type { Device } from '../types'
import { deviceName, formatTime } from '../domain'
import DeviceWallpaper from './DeviceWallpaper.vue'
import ConfirmDialog from './ConfirmDialog.vue'
import EmptyState from './EmptyState.vue'
import PageHeading from './PageHeading.vue'
import SearchField from './SearchField.vue'

interface SavedDeviceCard {
  id: string
  device: Device
  connectedAt: string | null
  method: string
  peerCode: string | null
  to: RouteLocationRaw
}
const props = defineProps<{ items: SavedDeviceCard[]; favorites?: boolean; disabled?: boolean }>()
const emit = defineEmits<{ delete: [itemId: string] }>()
const query = defineModel<string>({ required: true })
const app = useAppStore()
const router = useRouter()
const list = ref<HTMLOListElement>()
const selected = ref<string>()
const requested = computed(() => props.items.find(item => item.id === selected.value))
const deleteLabel = computed(() => props.favorites ? '删除设备和全部连接记录' : '仅删除这条连接记录')
const title = computed(() => props.favorites ? '收藏设备' : '连接记录')
const pageSize = 60
const limit = ref(pageSize)
const visibleItems = computed(() => props.items.slice(0, limit.value))
watch(query, () => { limit.value = pageSize })
watch(() => app.snapshot.account.username, () => { selected.value = undefined })
watch(requested, item => { if (!item) selected.value = undefined })

// Return to the same item after inspecting a detail, including a loaded second page.
onBeforeRouteLeave(to => {
  if (!['history-device', 'saved-history-device', 'favorite-device'].includes(String(to.name))) return
  const active = document.activeElement?.closest('li')
  app.listReturn = {
    favorites: !!props.favorites,
    top: list.value?.closest('.workspace')?.scrollTop || 0,
    limit: limit.value,
    index: active && list.value ? Array.from(list.value.children).indexOf(active) : -1,
    query: query.value,
  }
})
onMounted(async () => {
  const saved = app.listReturn
  app.listReturn = null
  if (!saved || saved.favorites !== !!props.favorites || saved.query !== query.value) return
  limit.value = saved.limit
  await nextTick()
  const workspace = list.value?.closest('.workspace')
  if (workspace) workspace.scrollTop = saved.top
  list.value?.children[saved.index]?.querySelector('a')?.focus({ preventScroll: true })
})

function confirmRemoval() {
  const item = requested.value
  if (!item || props.disabled) return
  selected.value = undefined
  emit('delete', item.id)
}
async function loadMore() {
  const index = limit.value
  limit.value += pageSize
  await nextTick()
  list.value?.children[index]?.querySelector('a')?.focus()
}
</script>

<template>
  <PageHeading :title="title">
    <span class="record-count" role="status">{{ query ? '匹配 ' : '共 ' }}{{ items.length }} {{ favorites ? '台设备' : '条记录' }}</span>
  </PageHeading>
  <div class="list-tools">
    <SearchField v-model="query" :label="favorites ? '搜索设备' : '搜索连接记录'" placeholder="搜索设备名称、备注或识别码" />
    <slot />
  </div>
  <ol v-if="items.length" ref="list" class="saved-device-list" aria-label="设备列表">
    <li v-for="item in visibleItems" :key="item.id" class="saved-device-item">
      <RouterLink :to="item.to" class="saved-device-card"
        :aria-label="deviceName(item.device) + '，' + (item.connectedAt ? formatTime(item.connectedAt) : '时间未记录') + '，查看详情'">
        <span class="saved-device-thumbnail" aria-hidden="true">
          <DeviceWallpaper :path="item.device.wallpaper" loading="lazy" decoding="async" />
        </span>
        <div class="saved-device-content">
          <h2 class="truncate" :title="deviceName(item.device)">{{ deviceName(item.device) }}</h2>
          <p class="saved-device-meta">{{ item.method }}<template v-if="item.peerCode">{{ item.method.includes('识别码') ? ' ' : ' · 识别码 ' }}{{ item.peerCode }}</template></p>
          <p v-if="item.device.note" class="truncate" :title="item.device.note">{{ item.device.note }}</p>
        </div>
        <div class="saved-device-time">
          <Clock3 :size="14" aria-hidden="true" />
          <time :datetime="item.connectedAt || undefined">{{ item.connectedAt ? formatTime(item.connectedAt) : '时间未记录' }}</time>
        </div>
        <ChevronRight class="saved-device-arrow" :size="17" aria-hidden="true" />
      </RouterLink>
      <button type="button" class="plain-icon saved-device-delete" :aria-label="deleteLabel + ' · ' + deviceName(item.device)"
        :title="deleteLabel" :disabled="disabled" @click="selected = item.id"><Trash2 :size="16" aria-hidden="true" /></button>
    </li>
  </ol>
  <EmptyState v-else :icon="query ? SearchX : favorites ? Star : History"
    :title="query ? (favorites ? '没有找到匹配设备' : '没有找到匹配记录') : (favorites ? '还没有收藏设备' : '还没有连接记录')"
    :detail="query ? '试试其他设备名称、备注或识别码。' : favorites ? '在设备详情页点击名称右侧的星标，即可收藏。' : '连接后可以在这里找到设备并再次连接。'">
    <button v-if="query" class="secondary" @click="query = ''">清除搜索条件</button>
    <template v-else>
      <button v-if="favorites && !app.snapshot.account.authenticated" class="secondary" @click="router.push('/login')">登录皎月连</button>
      <button class="primary" @click="router.push({ path: '/assist', query: { mode: 'other' } })">开始协助</button>
    </template>
  </EmptyState>
  <div v-if="limit < items.length" class="list-more">
    已显示 {{ limit }} / {{ items.length }}
    <button class="secondary" @click="loadMore">{{ favorites ? '显示更多设备' : '显示更多记录' }}</button>
  </div>
  <ConfirmDialog v-if="requested" :title="favorites ? '删除设备？' : '删除这条连接记录？'"
    :confirm="favorites ? '删除设备' : '删除记录'" :disabled="disabled" @cancel="selected = undefined" @confirm="confirmRemoval">
    <template v-if="favorites">将删除「{{ deviceName(requested.device) }}」的本机资料、收藏和全部连接记录，此操作无法撤销。皎月连中仍在线的设备会重新出现在「我的设备」。如只想取消收藏，请在详情页点击星标。</template>
    <template v-else>将删除「{{ deviceName(requested.device) }}」的这条记录（{{ requested.connectedAt ? formatTime(requested.connectedAt) : '时间未记录' }}）。设备资料、收藏和其他记录会保留。</template>
  </ConfirmDialog>
</template>

<style scoped>
.record-count, .list-more { color: var(--muted); font-size: var(--small); font-variant-numeric: tabular-nums; }
.list-tools, .list-more { display: flex; align-items: center; gap: 12px; flex-wrap: wrap; }
.list-tools { margin-bottom: var(--gap); justify-content: space-between; }
.list-more { margin: 20px 0; justify-content: center; }
.saved-device-list { margin: 0; padding: 0; list-style: none; border: 1px solid var(--line); border-radius: var(--radius-lg); background: var(--surface); }
.saved-device-item { position: relative; display: flex; align-items: center; border-radius: inherit; }
.saved-device-item + .saved-device-item { border-top: 1px solid var(--divider); border-top-left-radius: 0; border-top-right-radius: 0; }
.saved-device-item:not(:last-child) { border-bottom-left-radius: 0; border-bottom-right-radius: 0; }
.saved-device-item:hover, .saved-device-item:focus-within { background: var(--subtle); }
.saved-device-card {
  min-width: 0;
  display: grid;
  flex: 1;
  grid-template-columns: 104px minmax(0, 1fr) auto auto;
  align-items: center;
  gap: 18px;
  padding: 16px 10px 16px 18px;
  color: var(--ink);
  border-radius: inherit;
  outline-offset: -2px;
}
.saved-device-thumbnail { display: block; position: relative; width: 100%; aspect-ratio: 1.65; border-radius: var(--radius); background: var(--hover); overflow: hidden; }
.saved-device-content { min-width: 0; }
.saved-device-card h2 { font-size: 15px; }
.saved-device-card:hover h2, .saved-device-card:focus-visible h2 { color: var(--accent); }
.saved-device-card p, .saved-device-time { color: var(--muted); font-size: var(--small); }
.saved-device-card p { margin-top: 3px; }
.saved-device-time { display: flex; align-items: center; gap: 7px; font-variant-numeric: tabular-nums; white-space: nowrap; }
.saved-device-arrow { color: var(--quiet); }
.saved-device-delete { color: var(--quiet); margin-right: 12px; }
.saved-device-delete:enabled:hover, .saved-device-delete:focus-visible { color: var(--danger); background: var(--danger-soft); }
@container content (max-width: 640px) {
  .saved-device-card { grid-template-columns: 88px minmax(0, 1fr) auto; gap: 4px 12px; padding: 14px 6px 14px 14px; }
  .saved-device-thumbnail, .saved-device-arrow { grid-row: 1 / 3; }
  .saved-device-time { grid-column: 2; }
  .saved-device-arrow { grid-column: 3; }
  .saved-device-delete { margin-right: 8px; }
}
@container content (max-width: 400px) {
  .saved-device-card { grid-template-columns: minmax(0, 1fr) auto; }
  .saved-device-thumbnail { display: none; }
  .saved-device-time { grid-column: 1; }
  .saved-device-arrow { grid-column: 2; }
}
</style>
