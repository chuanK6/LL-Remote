<script setup lang="ts">
import { ref } from 'vue'
import { Eye, EyeOff } from 'lucide-vue-next'

defineOptions({ inheritAttrs: false })
defineProps<{ label: string }>()
const value = defineModel<string>({ required: true })
const visible = ref(false)
</script>

<template>
  <div class="password-field" @focusout="!($event.currentTarget as HTMLElement).contains($event.relatedTarget as Node | null) && (visible = false)">
    <input v-model="value" v-bind="$attrs" class="text-input" :type="visible ? 'text' : 'password'" />
    <button type="button" class="plain-icon" :aria-label="(visible ? '隐藏' : '显示') + label"
      :aria-pressed="visible" @click="visible = !visible">
      <EyeOff v-if="visible" :size="17" /><Eye v-else :size="17" />
    </button>
  </div>
</template>

<style scoped>
.password-field { position: relative; display: flex; align-items: center; min-width: 0; }
.text-input { padding-right: 40px; }
.plain-icon { position: absolute; right: 3px; }
</style>
