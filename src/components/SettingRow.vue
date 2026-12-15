<script setup lang="ts">
import { useId } from 'vue'
defineProps<{ label: string; detail?: string }>()
const labelId = useId()
const detailId = useId()
</script>

<template>
  <div class="setting-row" role="group" :aria-labelledby="labelId" :aria-describedby="detail ? detailId : undefined">
    <div>
      <div :id="labelId" class="setting-name">{{ label }}</div>
      <div v-if="detail" :id="detailId" class="setting-detail">{{ detail }}</div>
    </div>
    <div class="setting-control"><slot /></div>
  </div>
</template>
