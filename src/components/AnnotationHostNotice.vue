<script setup lang="ts">
import { computed, ref } from 'vue'
import { FolderOpen, RefreshCw } from 'lucide-vue-next'
import { bridge, native } from '../bridge'
import { useAppStore } from '../stores/app'
import FeedbackMessage from './FeedbackMessage.vue'

const app = useAppStore()
const host = computed(() => app.snapshot.annotationHost)
const endpoint = computed(() => {
  const address = host.value?.address
  if (!address || !host.value?.port) return ''
  return (address.includes(':') ? '[' + address + ']' : address) + ':' + host.value.port
})
const retrying = ref(false)
async function retry() {
  if (retrying.value || app.loading || !native) return
  retrying.value = true
  try {
    const value = await app.run(() => bridge.retryAnnotationHost())
    if (value) app.apply(value)
  } finally { retrying.value = false }
}
</script>

<template>
  <div v-if="host && (host.error || host.ready)" :class="host.error ? 'annotation-notice' : 'annotation-ready'">
    <div class="channel-row">
      <span>隐私屏与标注 · {{ host.ready ? '正在监听' : '未就绪' }}<template v-if="endpoint"> TCP {{ endpoint }}</template></span>
      <button type="button" class="tiny-button" :disabled="!native || app.loading || retrying" @click="retry">
        <RefreshCw :size="14" aria-hidden="true" />{{ retrying ? '正在重试…' : host.ready ? '刷新访问规则' : '重试服务' }}
      </button>
      <button type="button" class="tiny-button" :disabled="!native" @click="app.run(() => bridge.openAdvanced('logs'))">
        <FolderOpen :size="14" aria-hidden="true" />打开日志目录
      </button>
    </div>
    <FeedbackMessage v-if="host.error" :message="host.error" kind="warning" />
  </div>
</template>

<style scoped>
.annotation-notice, .annotation-ready { padding: 10px 14px; border: 1px solid var(--line); border-radius: var(--radius); color: var(--muted); background: var(--surface); }
.annotation-ready .channel-row span { color: var(--positive); }
.channel-row { display: flex; align-items: center; flex-wrap: wrap; gap: 6px; font-size: var(--small); }
.channel-row span { margin-right: auto; overflow-wrap: anywhere; }
.channel-row button { display: inline-flex; align-items: center; gap: 4px; }
</style>
