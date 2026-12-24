<script setup lang="ts">
import { computed, nextTick, ref } from 'vue'
import type { StreamPreferences } from '../types'
import SelectValue from './SelectValue'

defineProps<{ compact?: boolean; disabled?: boolean }>()
const emit = defineEmits<{ commit: [] }>()
const stream = defineModel<StreamPreferences>({ required: true })

const resolutions = ['1280x720', '1600x900', '1920x1080', '1920x1200', '2560x1440', '3440x1440', '3840x2160']
const frameRates = [24, 30, 48, 50, 60, 90, 120, 144, 165, 240]
const minBitrate = 1
const maxBitrate = 500
const resolution = computed({
  get: () => `${stream.value.width}x${stream.value.height}`,
  set: (value: string) => {
    const [width, height] = value.split('x').map(Number)
    stream.value = { ...stream.value, width, height }
  },
})
const fps = computed({
  get: () => stream.value.fps,
  set: (fps: number) => { stream.value = { ...stream.value, fps } },
})
const bitrate = computed({
  get: () => stream.value.bitrateKbps / 1000,
  set: (mbps: number) => { stream.value = { ...stream.value, bitrateKbps: Math.round(mbps * 1000) } },
})
let bitrateAtFocus: number | undefined
const bitrateHint = ref('')

function editBitrate(event: Event) {
  const value = (event.target as HTMLInputElement).valueAsNumber
  bitrateHint.value = ''
  if (value >= minBitrate && value <= maxBitrate) bitrate.value = value
}

async function commitBitrate(event: Event) {
  const input = event.target as HTMLInputElement
  const value = input.valueAsNumber
  if (!Number.isFinite(value) || value < minBitrate || value > maxBitrate) {
    bitrateHint.value = '码率范围为 1–500 Mbps，已恢复为有效值。'
  }
  if (Number.isFinite(value)) {
    bitrate.value = Math.min(maxBitrate, Math.max(minBitrate, input.valueAsNumber))
  }
  await nextTick()
  input.value = String(bitrate.value)
  if (bitrateAtFocus !== bitrate.value) await commitQuality()
  bitrateAtFocus = undefined
}

async function commitQuality() {
  await nextTick()
  emit('commit')
}
</script>

<template>
  <div class="quality-fields" :class="{ compact }">
    <div class="quality-row">
      <label for="quality-resolution">分辨率</label>
      <select id="quality-resolution" v-model="resolution" :disabled="disabled" @change="commitQuality">
        <SelectValue />
        <option v-for="preset in resolutions" :key="preset" :value="preset">{{ preset.replace('x', ' × ') }}</option>
        <option v-if="!resolutions.includes(resolution)" :value="resolution" disabled>{{ stream.width }} × {{ stream.height }}（已保存）</option>
      </select>
    </div>
    <div class="quality-row">
      <label for="quality-fps">帧率</label>
      <select id="quality-fps" v-model.number="fps" :disabled="disabled" @change="commitQuality">
        <SelectValue />
        <option v-for="preset in frameRates" :key="preset" :value="preset">{{ preset }} FPS</option>
        <option v-if="!frameRates.includes(fps)" :value="fps" disabled>{{ fps }} FPS（已保存）</option>
      </select>
    </div>
    <div class="quality-row">
      <label for="quality-bitrate">码率</label>
      <div class="bitrate-control">
        <input id="quality-bitrate" v-model.number="bitrate" type="range" :min="minBitrate" :max="maxBitrate" step="any"
          :aria-valuetext="`${bitrate} Mbps`" :disabled="disabled" @input="bitrateHint = ''" @change="commitQuality" />
        <input class="bitrate-number" type="number" :min="minBitrate" :max="maxBitrate" step="1"
          aria-label="码率数值（Mbps）" title="1–500 Mbps" :value="bitrate" :disabled="disabled"
          @focus="bitrateAtFocus = bitrate" @input="editBitrate" @blur="commitBitrate" @keydown.enter.prevent="($event.currentTarget as HTMLInputElement).blur()" />
        <span class="bitrate-unit" aria-hidden="true">Mbps</span>
      </div>
    </div>
    <p v-if="bitrateHint" class="quality-hint" role="status">{{ bitrateHint }}</p>
  </div>
</template>

<style scoped>
.quality-fields:not(.compact) {
  display: grid; grid-template-columns: minmax(136px, 1fr) minmax(110px, .8fr) minmax(220px, 1.8fr);
  gap: var(--space-4); padding: 10px 0 18px;
}
.quality-row { display: grid; align-items: center; gap: 8px; min-width: 0; color: var(--text); font-size: var(--small); }
.quality-row select { width: 100%; min-width: 0; }
.bitrate-control { display: grid; grid-template-columns: minmax(0, 1fr) 70px auto; align-items: center; gap: 8px; }
.bitrate-control input { width: 100%; min-width: 0; margin: 0; }
.bitrate-control input[type=range] { height: 24px; }
.bitrate-number { padding-inline: 6px; font-variant-numeric: tabular-nums; }
.bitrate-unit { font-size: var(--caption); color: var(--muted); }
.quality-hint { grid-column: 1 / -1; font-size: var(--caption); color: var(--warning); }
.compact .quality-row { grid-template-columns: 3em minmax(0, 1fr); min-height: 44px; }
.compact .bitrate-control { grid-template-columns: minmax(0, 1fr) 63px auto; gap: 5px; }
@container content (max-width: 590px) {
  .quality-fields:not(.compact) { grid-template-columns: repeat(2, minmax(0, 1fr)); }
  .quality-row:last-of-type { grid-column: 1 / -1; }
}
</style>
