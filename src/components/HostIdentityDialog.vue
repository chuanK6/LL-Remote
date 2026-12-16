<script setup lang="ts">
import { computed, nextTick, ref, watch } from 'vue'
import { bridge } from '../bridge'
import { formatTime, normalizeError } from '../domain'
import { useAppStore } from '../stores/app'
import FeedbackMessage from './FeedbackMessage.vue'

const app = useAppStore()
const dialog = ref<HTMLDialogElement>()
const noteInput = ref<HTMLTextAreaElement>()
const note = ref('')
const error = ref('')
const saving = ref(false)
const addingNote = ref(false)
const prompt = computed(() => app.snapshot.session.hostIdentityPrompt)
const sessionId = computed(() => app.snapshot.session.id)
const waiting = computed(() => app.snapshot.session.stage === 'awaitingHostIdentity' && !!prompt.value)

watch(waiting, async value => {
  await nextTick()
  if (value) {
    note.value = ''
    error.value = ''
    addingNote.value = false
    if (!dialog.value?.open) dialog.value?.showModal()
  } else {
    dialog.value?.close()
  }
}, { immediate: true, flush: 'post' })

async function submit(sameHost: boolean) {
  if (saving.value) return
  if (!sameHost && !note.value.trim()) {
    error.value = '请填写这台电脑的备注后继续。'
    await nextTick()
    noteInput.value?.focus()
    return
  }
  const id = sessionId.value
  if (!id) return
  saving.value = true
  error.value = ''
  try {
    await bridge.hostIdentityDecision(id, sameHost, note.value)
    dialog.value?.close()
  } catch (caught) {
    error.value = normalizeError(caught).message
  } finally {
    saving.value = false
  }
}

async function chooseDifferent() {
  addingNote.value = true
  await nextTick()
  noteInput.value?.focus()
}

async function cancelConnection() {
  if (saving.value) return
  saving.value = true
  try {
    app.snapshot.session = await bridge.cancel()
    dialog.value?.close()
  } catch (caught) {
    error.value = normalizeError(caught).message
  } finally {
    saving.value = false
  }
}
</script>

<template>
  <dialog ref="dialog" class="app-dialog host-identity-dialog" aria-labelledby="hostIdentityTitle"
    @cancel.prevent="cancelConnection">
    <h2 id="hostIdentityTitle">发现同名设备</h2>
    <template v-if="prompt">
      <p>此主机「{{ prompt.hostName }}」与最近连接的「{{ prompt.recentDeviceName }}」是同一台电脑吗？</p>
      <p v-if="prompt.lastConnectedAt" class="setting-detail">最近连接于 {{ formatTime(prompt.lastConnectedAt) }}</p>
      <p v-if="!addingNote">主机名相同，但配对身份不同。确认是同一台后，连接成功时会合并资料和记录。若是不同电脑，请添加备注。</p>
      <label v-else class="host-identity-note" for="hostIdentityNote">为这台不同的电脑添加备注</label>
      <textarea v-if="addingNote" id="hostIdentityNote" ref="noteInput" v-model="note" maxlength="256"
        rows="3" autocomplete="off" placeholder="例如：书房电脑" @input="error = ''" />
    </template>
    <FeedbackMessage :message="error" kind="error" />
    <div class="page-actions">
      <template v-if="addingNote">
        <button type="button" class="secondary" :disabled="saving" @click="addingNote = false">返回</button>
        <button type="button" class="primary" :disabled="saving" @click="submit(false)">保存备注并继续</button>
      </template>
      <template v-else>
        <button type="button" class="secondary" :disabled="saving" @click="cancelConnection">取消连接</button>
        <button type="button" class="secondary" :disabled="saving" @click="chooseDifferent">不是，分别保存</button>
        <button type="button" class="primary" :disabled="saving" @click="submit(true)">是，合并配置</button>
      </template>
    </div>
  </dialog>
</template>

<style scoped>
.host-identity-dialog { width: min(520px, calc(100vw - 32px)); overflow-wrap: anywhere; }
.host-identity-note { display: block; margin: 16px 0 7px; font-size: var(--small); font-weight: 600; }
.host-identity-dialog textarea { width: 100%; resize: vertical; }
.host-identity-dialog .page-actions { flex-wrap: wrap; }
</style>
