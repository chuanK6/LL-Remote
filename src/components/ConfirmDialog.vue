<script setup lang="ts">
import { onBeforeUnmount, onMounted, ref, useId } from 'vue'
import { TriangleAlert } from 'lucide-vue-next'

defineProps<{ title: string; confirm: string; busy?: boolean; disabled?: boolean }>()
defineEmits<{ confirm: []; cancel: [] }>()
const dialog = ref<HTMLDialogElement>()
const titleId = useId()
const detailId = useId()
onMounted(() => dialog.value?.showModal())
onBeforeUnmount(() => dialog.value?.close())
</script>

<template>
  <dialog ref="dialog" class="app-dialog" :aria-labelledby="titleId" :aria-describedby="detailId"
    @cancel.prevent="!busy && $emit('cancel')">
    <h2 :id="titleId" class="panel-title"><TriangleAlert :size="20" aria-hidden="true" />{{ title }}</h2>
    <p :id="detailId"><slot /></p>
    <div class="page-actions">
      <button type="button" autofocus class="secondary" :disabled="busy" @click="$emit('cancel')">取消</button>
      <button type="button" class="danger" :disabled="disabled || busy" @click="$emit('confirm')">
        <span v-if="busy" class="spinner" aria-hidden="true" />{{ busy ? '正在处理…' : confirm }}
      </button>
    </div>
  </dialog>
</template>

<style scoped>
.panel-title > svg { color: var(--danger); }
p { white-space: pre-line; }
</style>
