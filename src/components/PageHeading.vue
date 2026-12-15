<script setup lang="ts">
defineProps<{ title: string; description?: string }>()
</script>

<template>
  <header class="page-heading">
    <div>
      <h1 class="page-title">{{ title }}</h1>
      <p v-if="description" class="page-description">{{ description }}</p>
    </div>
    <div v-if="$slots.default" class="heading-actions"><slot /></div>
  </header>
</template>

<style scoped>
.page-heading {
  display: flex;
  align-items: center;
  justify-content: space-between;
  flex-wrap: wrap;
  gap: var(--space-3);
  margin-bottom: var(--space-5);
}
.page-heading > div:first-child { flex: 1 1 220px; min-width: 0; }
.page-title { letter-spacing: -.025em; }
.page-description { margin-top: 6px; color: var(--muted); font-size: var(--small); }
.heading-actions { display: flex; gap: 8px; align-items: center; flex-wrap: wrap; max-width: 100%; }
@media (max-height: 560px) { .page-heading { margin-bottom: var(--space-3); } }
</style>
