<script setup lang="ts">
import { nextTick, type Component } from 'vue'

const model = defineModel<string>({ required: true })
const props = defineProps<{ label: string; options: { id: string; label: string; icon?: Component }[] }>()
async function navigate(event: KeyboardEvent, index: number) {
  const count = props.options.length
  const keys: Record<string, number> = { ArrowRight: (index + 1) % count, ArrowLeft: (index + count - 1) % count, Home: 0, End: count - 1 }
  const next = keys[event.key]
  if (next === undefined) return
  event.preventDefault()
  const group = (event.currentTarget as HTMLElement).parentElement
  model.value = props.options[next].id
  await nextTick()
  group?.querySelectorAll('button')[next]?.focus()
}
</script>

<template>
  <div class="segments" role="group" :aria-label="label">
    <button v-for="(option, index) in options" :key="option.id" type="button" :aria-pressed="model === option.id"
      @click="model = option.id" @keydown="navigate($event, index)">
      <component v-if="option.icon" :is="option.icon" :size="16" aria-hidden="true" />{{ option.label }}
    </button>
  </div>
</template>

<style scoped>
.segments {
  display: flex;
  padding: 3px;
  border: 1px solid var(--line);
  border-radius: 10px;
  background: var(--hover);
  gap: 3px;
  max-width: 100%;
}
button {
  display: flex; flex: 1 1 auto; align-items: center; justify-content: center;
  gap: 7px; min-height: var(--control-sm); padding: 5px 14px;
  font-size: var(--small); color: var(--muted); font-weight: var(--medium);
  border-radius: 7px; border: 1px solid transparent;
}
button:hover { color: var(--ink); background: var(--pressed); }
button[aria-pressed=true] {
  background: var(--surface); color: var(--accent); border-color: var(--line);
  box-shadow: 0 1px 3px #18315610;
}
@container content (max-width: 520px) {
  button { padding-inline: 8px; }
  svg { display: none; }
}
</style>
