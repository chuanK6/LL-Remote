<script setup lang="ts">
import { nextTick, ref, watch } from 'vue'
import { bridge } from '../bridge'
import { normalizeError } from '../domain'
import { ROLE_SWITCH_DESCRIPTION } from '../role-switch'
import { useAppStore } from '../stores/app'
import FeedbackMessage from './FeedbackMessage.vue'

const app = useAppStore()
const dialog = ref<HTMLDialogElement>()
const enableButton = ref<HTMLButtonElement>()
const pending = ref(false)
const error = ref('')

watch(() => [app.snapshot.session.id, app.snapshot.session.stage], async () => {
  await nextTick()
  if (app.snapshot.session.stage === 'awaitingRoleSwitch') {
    error.value = ''
    if (!dialog.value?.open) dialog.value?.showModal()
    enableButton.value?.focus()
  } else {
    dialog.value?.close()
  }
}, { immediate: true, flush: 'post' })

async function decide(enabled: boolean) {
  const id = app.snapshot.session.id
  if (!id || pending.value) return
  pending.value = true
  error.value = ''
  try {
    await bridge.roleSwitchDecision(id, enabled)
    dialog.value?.close()
  } catch (caught) {
    error.value = normalizeError(caught).message
  } finally {
    pending.value = false
  }
}
</script>

<template>
  <dialog ref="dialog" class="app-dialog role-switch-dialog" aria-labelledby="roleSwitchTitle" @cancel.prevent="decide(false)">
    <h2 id="roleSwitchTitle">是否开启自动切换角色？</h2>
    <p>本机与被控制端的组网地址相同，需要暂时关闭本机接受控制后继续连接。</p>
    <p>{{ ROLE_SWITCH_DESCRIPTION }}</p>
    <FeedbackMessage :message="error" kind="error" />
    <div class="page-actions">
      <button class="secondary" :disabled="pending" @click="decide(false)">停止连接</button>
      <button ref="enableButton" class="primary" :disabled="pending" @click="decide(true)">开启功能</button>
    </div>
  </dialog>
</template>
