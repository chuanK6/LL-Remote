<script setup lang="ts">
import { ref } from 'vue'
import { bridge, native } from '../bridge'
import { useAppStore } from '../stores/app'
import FeedbackMessage from './FeedbackMessage.vue'

const app = useAppStore()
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
  <div v-if="app.snapshot.annotationHost?.error" class="annotation-notice">
    <FeedbackMessage :message="app.snapshot.annotationHost.error" kind="warning" />
    <button type="button" class="tiny-button" :disabled="!native || app.loading || retrying" @click="retry">{{ retrying ? '正在重试标注…' : '重试标注' }}</button>
  </div>
</template>

<style scoped>
.annotation-notice { margin: 8px 0 12px; }
.annotation-notice button { margin-top: 4px; }
</style>
