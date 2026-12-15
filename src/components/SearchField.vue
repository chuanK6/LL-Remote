<script setup lang="ts">
import { ref } from 'vue'
import { Search, X } from 'lucide-vue-next'

defineProps<{ label: string; placeholder: string }>()
const query = defineModel<string>({ required: true })
const field = ref<HTMLInputElement>()
function clear() {
  query.value = ''
  field.value?.focus()
}
</script>

<template>
  <div class="search-field">
    <Search :size="17" aria-hidden="true" />
    <input ref="field" v-model="query" class="text-input" type="search" :aria-label="label"
      :placeholder="placeholder" autocomplete="off" @keydown.esc="!$event.isComposing && clear()" />
    <button v-if="query" class="plain-icon" type="button" aria-label="清除搜索" @click="clear"><X :size="16" /></button>
  </div>
</template>

<style scoped>
.search-field { position: relative; display: flex; align-items: center; flex: 1 1 220px; max-width: 400px; }
.search-field > svg { position: absolute; left: 12px; color: var(--muted); pointer-events: none; }
.text-input { padding-inline: 37px 36px; }
.text-input::-webkit-search-cancel-button { display: none; }
.plain-icon { position: absolute; right: 3px; }
</style>
