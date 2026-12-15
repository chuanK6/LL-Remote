<script setup lang="ts">
defineProps<{ modelValue: boolean; label: string; disabled?: boolean }>()
defineEmits<{ 'update:modelValue': [value: boolean] }>()
</script>

<template>
  <button type="button" :class="['toggle', { on: modelValue }]" role="switch"
    :aria-label="label" :aria-checked="modelValue" :disabled="disabled"
    @click="$emit('update:modelValue', !modelValue)">
    <span />
  </button>
</template>

<style scoped>
.toggle {
  display: flex;
  align-items: center;
  justify-content: center;
  width: 42px;
  height: var(--control-sm);
  flex: none;
  border-radius: var(--radius);
}
.toggle span {
  display: flex;
  align-items: center;
  width: 40px;
  height: 22px;
  padding: 3px;
  border-radius: 20px;
  background: #8492a7;
  transition: background-color var(--fast);
}
.toggle span::before {
  content: "";
  width: 16px;
  height: 16px;
  background: white;
  border-radius: 50%;
  box-shadow: 0 1px 3px #12253c2e;
  transition: transform 155ms ease;
}
.toggle.on span { background: var(--accent); }
.toggle.on span::before { transform: translateX(18px); }
.toggle:enabled:hover span { background: var(--muted); }
.toggle.on:enabled:hover span { background: var(--accent-hover); }
.toggle:enabled:active span::before { scale: .88; }
.toggle:disabled span { background: var(--control-border); }
.toggle.on:disabled span { background: #96b6ee; }
@media (forced-colors: active) {
  .toggle span { border: 1px solid ButtonText; }
  .toggle span::before { background: ButtonText; }
}
</style>
