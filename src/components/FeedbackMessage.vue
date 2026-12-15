<script setup lang="ts">
import { CircleAlert, CircleCheck, Info, TriangleAlert } from 'lucide-vue-next'

withDefaults(defineProps<{ message?: string; kind?: 'warning' | 'error' | 'success' | '' }>(), { kind: '' })
const icons = { warning: TriangleAlert, error: CircleAlert, success: CircleCheck, '': Info }
</script>

<template>
  <div v-if="message || $slots.default" :class="['inline-message', kind]" :role="kind === 'error' ? 'alert' : 'status'">
    <component :is="icons[kind]" :size="16" aria-hidden="true" />
    <div class="message-text"><slot>{{ message }}</slot></div>
    <slot name="action" />
  </div>
</template>

<style scoped>
.inline-message {
  display: flex;
  align-items: flex-start;
  gap: 9px;
  background: var(--accent-soft);
  color: var(--accent-pressed);
  font-size: var(--small);
  border-radius: var(--radius);
  padding: 11px 14px;
}
.inline-message:not(:first-child) { margin-top: 12px; }
.inline-message:not(:last-child) { margin-bottom: 12px; }
.inline-message > svg { margin-top: 2px; }
.message-text { flex: 1; min-width: 0; align-self: center; overflow-wrap: anywhere; white-space: pre-line; }
.warning { color: var(--warning); background: var(--warning-soft); }
.error { color: var(--danger); background: var(--danger-soft); }
.success { color: var(--positive); background: var(--positive-soft); }
</style>
