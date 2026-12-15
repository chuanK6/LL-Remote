<script setup lang="ts">
import type { Component } from 'vue'
defineProps<{ icon: Component; title: string; detail?: string }>()
</script>

<template>
  <section class="empty-state">
    <component :is="icon" :size="32" :stroke-width="1.6" aria-hidden="true" />
    <h2>{{ title }}</h2>
    <p v-if="detail">{{ detail }}</p>
    <div v-if="$slots.default" class="page-actions"><slot /></div>
  </section>
</template>

<style scoped>
.empty-state { text-align: center; padding: clamp(28px, 8vh, 72px) 20px; }
.empty-state > svg { color: var(--quiet); margin-bottom: 12px; }
.empty-state p { font-size: var(--small); color: var(--muted); margin-top: 6px; }
.page-actions { justify-content: center; margin-top: 16px; }
</style>
