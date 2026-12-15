<script setup lang="ts">
import { onMounted, ref } from 'vue'
import { useRoute } from 'vue-router'
import { Activity, Boxes, RefreshCw } from 'lucide-vue-next'
import { bridge, native } from '../bridge'
import { useAppStore } from '../stores/app'
import type { Diagnostic } from '../types'
import PageHeading from '../components/PageHeading.vue'
import SettingRow from '../components/SettingRow.vue'
import FeedbackMessage from '../components/FeedbackMessage.vue'

const app = useAppStore()
const route = useRoute()
const rows = ref<Diagnostic[]>([])
const checking = ref(false)
const failed = ref(false)
const statuses: Record<string, string> = { ok: '正常', unknown: '未确认', error: '需处理', skipped: '未检查' }

async function check() {
  if (app.loading || checking.value) return
  checking.value = true
  try {
    const id = typeof route.query.device === 'string' ? route.query.device : app.selectedDeviceId
    const result = await app.run(() => bridge.diagnostics(id))
    failed.value = !result
    if (result) rows.value = result
  } finally { checking.value = false }
}
onMounted(() => { if (native) void check() })
</script>

<template>
  <PageHeading title="连接诊断" description="检查账号、组网、Sunshine、配对和串流。诊断不包含密码或 PIN。">
    <button class="primary" :disabled="app.loading || !native" @click="check">
      <RefreshCw :size="16" :class="{ spinning: checking }" />{{ checking ? '正在检查…' : '重新检查' }}
    </button>
  </PageHeading>
  <FeedbackMessage v-if="!native" message="请在 Windows 桌面版运行诊断，获取真实组件与连接状态。" />
  <div class="settings-groups">
    <section class="page-section">
      <h2 class="panel-title"><Boxes :size="18" />内核组件</h2>
      <SettingRow v-for="component in app.snapshot.components" :key="component.name" :label="component.name" :detail="component.detail">
        <span class="value-text">{{ component.version }}</span>
        <span class="status-label" :class="{ good: component.ready, failed: !component.available }">
          {{ component.ready ? '已就绪' : component.running ? '正在运行' : component.available ? '已安装' : '资源缺失' }}
        </span>
      </SettingRow>
      <p v-if="!app.snapshot.components.length" class="setting-detail">
        {{ !native ? '网页预览无法读取 Windows 组件。' : checking ? '正在读取组件信息…' : '暂未取得组件信息。' }}
      </p>
    </section>
    <section class="page-section" :aria-busy="checking">
      <h2 class="panel-title"><Activity :size="18" />连接步骤</h2>
      <FeedbackMessage v-if="failed" kind="warning" :message="rows.length ? '未能完成检查，下方保留上次结果。' : '未能完成检查，请重试或在设置中查看运行日志。'" />
      <p v-else-if="checking" class="setting-detail" role="status"><span class="spinner" />正在检查连接，请稍候…</p>
      <p v-else-if="!rows.length" class="setting-detail">尚无检查结果。</p>
      <SettingRow v-for="row in rows" :key="row.name" :label="row.name" :detail="row.detail">
        <span class="status-label" :class="{ good: row.status === 'ok', failed: row.status === 'error', attention: row.status === 'unknown' }">
          {{ statuses[row.status] || row.status }}
        </span>
      </SettingRow>
    </section>
  </div>
</template>

<style scoped>
p.setting-detail { padding-block: 12px 16px; }
.spinner { margin-right: 8px; }
</style>
