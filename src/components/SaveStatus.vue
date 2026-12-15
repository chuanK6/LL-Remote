<script setup lang="ts">
import { ref, watch } from 'vue'
import { Check } from 'lucide-vue-next'
import { useAppStore } from '../stores/app'
const app = useAppStore()
// A newly opened page should not claim an earlier page's successful save.
const status = ref<typeof app.saveStatus>('')
watch(() => app.saveStatus, value => {
  if (value !== 'saved' || status.value === 'saving') status.value = value
})
</script>

<template>
  <span class="save-status" role="status" aria-live="polite">
    <template v-if="status === 'saving'"><span class="spinner" />正在保存…</template>
    <template v-else-if="status === 'saved'"><Check :size="16" />已保存</template>
    <template v-else>修改后自动保存</template>
  </span>
</template>

<style scoped>
.save-status {
  display: inline-flex; gap: 6px; min-width: 7.5em; justify-content: flex-end; align-items: center;
  color: var(--muted); font-size: var(--caption);
}
.save-status svg { color: var(--positive); }
</style>
