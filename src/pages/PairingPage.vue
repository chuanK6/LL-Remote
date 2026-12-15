<script setup lang="ts">
import { Copy, KeyRound } from 'lucide-vue-next'
import { useRouter } from 'vue-router'
import EmptyState from '../components/EmptyState.vue'
import { bridge } from '../bridge'
import { useAppStore } from '../stores/app'
import PageHeading from '../components/PageHeading.vue'
import FeedbackMessage from '../components/FeedbackMessage.vue'
const app = useAppStore()
const router = useRouter()
async function cancel() { await app.run(async () => { app.snapshot.session = await bridge.cancel() }) }
async function copyPin() {
  const pin = app.snapshot.session.pin
  if (!pin) return
  try { await navigator.clipboard.writeText(pin); app.tell('配对 PIN 已复制，请告知被控端。') }
  catch { app.tell('无法访问剪贴板，请将四位 PIN 告知被控端。') }
}
</script>
<template>
  <PageHeading title="首次配对 · 授权远程桌面" />
  <section v-if="app.snapshot.session.stage === 'pairing' && app.snapshot.session.pin" class="panel pairing-content">
    <p>请将下方四位 PIN 告知被控端，等待对方确认。</p>
    <div class="pairing-code" aria-label="配对 PIN" role="status">{{ app.snapshot.session.pin }}</div>
    <div class="page-actions">
      <button class="primary" @click="copyPin"><Copy :size="16" />复制 PIN</button>
      <button class="secondary" :disabled="app.loading" @click="cancel">取消配对</button>
    </div>
    <ol>
      <li>被控电脑的 LL远程会自动弹出确认窗口。</li>
      <li>请对方核对设备，输入 PIN 并点击「确认并允许连接」。</li>
      <li>确认后本机将自动进入桌面，后续连接可复用配对授权。</li>
    </ol>
    <FeedbackMessage message="对方没有看到弹窗时，请对方验证 Sunshine 管理账号，或在 Sunshine 常用设置中确认配对。" />
  </section>
  <EmptyState v-else :icon="KeyRound" title="当前没有待确认的配对请求" detail="首次连接需要配对时，四位 PIN 会显示在这里。">
    <button class="secondary" @click="router.push('/assist')">返回开始协助</button>
  </EmptyState>
</template>

<style scoped>
.pairing-content { text-align: center; }
.pairing-code { margin-block: 14px; font: 600 44px/1.2 var(--mono); letter-spacing: .24em; padding-left: .24em; color: var(--accent); user-select: all; }
.page-actions { justify-content: center; }
ol { margin: 24px auto 0; padding: 16px 0 0 24px; border-top: 1px solid var(--divider); color: var(--text); line-height: 2; text-align: left; }
.inline-message { text-align: left; }
</style>
