<script setup lang="ts">
defineProps<{ outgoing?: boolean; ready?: boolean }>()
</script>

<template>
  <!-- The blue screen is this computer. Arrow direction follows the selected role. -->
  <svg viewBox="0 0 166 74" class="connection-graphic" aria-hidden="true" fill="none">
    <g stroke-linecap="round" stroke-linejoin="round" stroke-width="2">
      <path d="M62 35H113" :stroke="ready ? 'var(--positive)' : '#8ba9e6'" stroke-dasharray="2 5"/>
      <rect x="3" y="9" width="64" height="45" rx="6" fill="white" stroke="#608be0"/>
      <path d="M29 55v7m12-7v7M21 63h28" stroke="#608be0"/>
      <rect x="7" y="13" width="56" height="37" rx="3" fill="#c5d9ff"/>
      <path d="M7 43c15-3 26-22 56-21v25q0 3-3 3H10q-3 0-3-3Z" fill="#8ab1ff"/>
      <path d="M7 46c24 1 29-18 56-13v14q0 3-3 3H10q-3 0-3-3Z" fill="#3c76e8"/>
      <rect x="112" y="21" width="47" height="33" rx="4" fill="white" stroke="#8da6cd"/>
      <path d="M108 54h55c0 4-2 5-5 5h-45c-3 0-5-1-5-5Z" fill="#d3e1fa" stroke="#8da6cd"/>
      <rect x="116" y="25" width="39" height="26" rx="1" fill="#e3edfe"/>
      <path d="m132 32 10 5-4 1 3 5-2 1-3-5-3 3Z" fill="#829dcd" stroke="#829dcd" stroke-width="1"/>
      <circle cx="89" cy="35" r="10" :fill="ready ? 'var(--positive)' : 'var(--accent)'"/>
      <path :d="outgoing ? 'M84 35h10m-4-4 4 4-4 4' : 'M94 35H84m4-4-4 4 4 4'" stroke="white" stroke-width="1.6"/>
    </g>
  </svg>
</template>

<style scoped>
.connection-graphic { flex: none; width: clamp(115px, 18cqw, 166px); }
</style>
