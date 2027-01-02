<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { ArrowUpCircle, ExternalLink, Download } from 'lucide-vue-next'
import type { UnlistenFn } from '@tauri-apps/api/event'
import { bridge } from '../bridge'
import { normalizeError } from '../domain'
import { useAppStore } from '../stores/app'
import { useUpdatesStore } from '../stores/updates'
import type { UpdateProgress } from '../types'
import FeedbackMessage from './FeedbackMessage.vue'

const props = defineProps<{ incoming: boolean }>()
const app = useAppStore()
const updates = useUpdatesStore()
const dialog = ref<HTMLDialogElement>()
const progress = ref<UpdateProgress | null>(null)
const canceling = ref(false)
const error = ref('')
const canceled = ref(false)
const online = computed(() => !app.snapshot.portable && !!updates.latest?.installer)
const connected = computed(() => props.incoming || app.busy || ['disconnecting', 'disconnectFailed'].includes(app.snapshot.session.stage))
const date = computed(() => {
  const time = Date.parse(updates.latest?.publishedAt || '')
  return Number.isFinite(time) ? new Date(time).toLocaleDateString('zh-CN') : ''
})
const size = (bytes: number) => (bytes / 1024 / 1024).toFixed(1) + ' MB'
const status = computed(() => {
  const state = progress.value
  if (!state) return ''
  if (state.phase === 'installing') return '正在退出 LL远程，安装完成后将自动打开…'
  if (canceling.value) return '正在取消下载…'
  if (state.phase === 'verifying') return '正在校验安装包和本机安装信息…'
  if (!state.received) return '正在获取安装包…'
  return '正在下载 ' + Math.floor(state.received * 100 / state.total) + '%　' + size(state.received) + ' / ' + size(state.total)
})

// Keep release notes as plain text. Remote HTML, images and links never become active content.
const notes = computed(() => {
  const result: { heading: boolean; text: string }[] = []
  let downloads = false
  for (const raw of (updates.latest?.notes || '').split(/\r?\n/)) {
    const line = raw.trim()
    if (/^##\s/.test(line)) downloads = /^##\s+下载$/.test(line)
    if (downloads || !line || /^#\s+LL远程|^Windows x64 ·|^!\[/.test(line)) continue
    const text = line.replace(/^#{1,6}\s+/, '').replace(/^[-*]\s+/, '• ')
      .replace(/\[([^\]]+)\]\([^)]+\)/g, '$1').replace(/\*\*|\x60/g, '')
    result.push({ heading: /^#{1,6}\s/.test(line), text })
  }
  return result
})

watch(() => updates.open, open => {
  if (open) {
    error.value = ''
    canceled.value = false
    dialog.value?.showModal()
  } else dialog.value?.close()
}, { flush: 'post' })

async function install() {
  const release = updates.latest
  if (!release?.installer || !online.value || progress.value || connected.value) return
  error.value = ''
  canceled.value = false
  progress.value = { phase: 'downloading', received: 0, total: release.installer.size }
  let stop: UnlistenFn | undefined
  try {
    stop = await bridge.listenUpdateProgress(value => { progress.value = value })
    if (canceling.value) {
      canceled.value = true
      progress.value = null
      return
    }
    await bridge.installUpdate(release.version, release.installer.sha256)
    progress.value = { phase: 'installing', received: 0, total: 0 }
  } catch (caught) {
    const failure = normalizeError(caught)
    canceled.value = failure.code === 'CANCELED'
    if (!canceled.value) error.value = failure.message
    progress.value = null
  } finally {
    canceling.value = false
    stop?.()
  }
}

async function cancel() {
  canceling.value = true
  try {
    if (!await bridge.cancelUpdate()) canceling.value = false
  } catch (caught) {
    canceling.value = false
    error.value = normalizeError(caught).message
  }
}

async function showRelease() {
  try { await bridge.openReleasePage() }
  catch (caught) { error.value = normalizeError(caught).message }
}
</script>

<template>
  <dialog ref="dialog" class="app-dialog update-dialog" aria-labelledby="updateTitle"
    @cancel="progress && $event.preventDefault()" @close="updates.open = false">
    <h2 class="panel-title" id="updateTitle">
      <ArrowUpCircle :size="22" />
      {{ updates.checking ? '正在检查更新…' : updates.failure ? '检查更新失败' : updates.latest ? '发现新版本 v' + updates.latest.version : '已是最新版本' }}
    </h2>
    <div class="version-line">
      <span>当前版本 v{{ app.snapshot.version }}</span>
      <template v-if="!updates.checking && !updates.failure && updates.latest">
        <span v-if="date">{{ date }} 发布</span>
        <span v-if="online && updates.latest.installer">安装包 {{ size(updates.latest.installer.size) }}</span>
      </template>
    </div>
    <template v-if="!updates.checking && !updates.failure && updates.latest">
      <section class="notes" tabindex="0" aria-label="更新内容">
        <div v-for="(line, index) in notes" :key="index" :class="{ heading: line.heading }">{{ line.text }}</div>
        <div v-if="!notes.length">此版本未提供更新说明，可前往 GitHub 发布页查看详情。</div>
      </section>
      <div v-if="progress" class="transfer" role="status">
        <span>{{ status }}</span>
        <progress v-if="progress.phase === 'downloading'" :max="progress.total" :value="progress.received" aria-label="下载进度" />
      </div>
      <FeedbackMessage v-else-if="online && connected" kind="warning" message="请先结束远控或被控连接，再进行在线更新。" />
      <p v-else-if="online">校验通过后将退出 LL远程，在原目录升级并自动打开。账号、设置和配对都会保留。</p>
      <p v-else-if="app.snapshot.portable">便携版请前往发布页下载完整 ZIP。退出旧版后，保留 Data 和 config，解压到新目录。</p>
      <p v-else>暂时无法核对安装位置或新版安装包。请前往发布页下载，退出 LL远程后手动升级。</p>
      <p v-if="canceled" role="status">已取消下载。</p>
    </template>
    <FeedbackMessage :message="error || updates.failure" kind="error" />
    <div class="page-actions">
      <template v-if="!progress">
        <button class="tiny-button" @click="showRelease"><ExternalLink :size="14" />GitHub 发布页</button>
        <button class="secondary" autofocus @click="updates.open = false">{{ updates.latest ? '稍后再说' : '关闭' }}</button>
        <button v-if="updates.failure || error" class="primary" @click="error = ''; updates.check(true)">重新检查</button>
        <button v-else-if="online && !updates.checking" class="primary" :disabled="connected || app.loading || !app.initialized" @click="install">
          <Download :size="16" />在线更新并重启应用
        </button>
      </template>
      <button v-else-if="progress.phase !== 'installing'" class="secondary" :disabled="canceling" @click="cancel">取消下载</button>
    </div>
  </dialog>
</template>

<style scoped>
.update-dialog { width: min(554px, calc(100vw - 32px)); }
.update-dialog[open] { display: flex; flex-direction: column; }
.update-dialog > :not(.notes) { flex: none; }
.panel-title > svg { color: var(--accent); }
.version-line { display: flex; flex-wrap: wrap; gap: 4px 18px; color: var(--muted); font-size: var(--small); margin-top: 6px; }
.notes {
  margin-top: var(--space-4); max-height: min(36vh, 320px); min-height: 64px; overflow: auto;
  line-height: 1.7; overflow-wrap: anywhere; user-select: text; padding: 12px 16px;
  background: var(--subtle); border-radius: var(--radius); color: var(--text);
}
.notes > div + div { margin-top: 6px; }
.notes .heading { color: var(--ink); font-weight: var(--strong); }
.notes > div + .heading { margin-top: 14px; }
.update-dialog p, .transfer { font-size: var(--small); }
.transfer { margin-top: 12px; color: var(--accent); font-variant-numeric: tabular-nums; }
progress { display: block; width: 100%; height: 8px; accent-color: var(--accent); margin-top: 6px; }
.page-actions .tiny-button { margin-right: auto; }
.page-actions:empty { display: none; }
</style>
