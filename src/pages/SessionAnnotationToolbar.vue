<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from 'vue'
import { invoke } from '@tauri-apps/api/core'
import { getCurrentWindow } from '@tauri-apps/api/window'
import { CircleAlert, Hand, Pencil, RefreshCw, RotateCcw, SlidersHorizontal, Trash2, Undo2, X, ZoomIn, ZoomOut } from 'lucide-vue-next'
import { bridge } from '../bridge'
import { normalizeError } from '../domain'
import { emptySession, type SessionPatch, type SessionSnapshot } from '../types'

const session = ref(emptySession())
const applying = ref(false)
const error = ref('')
const annotation = computed(() => session.value.annotation)
const toolbarActive = computed(() => session.value.stage === 'streaming'
  && session.value.viewing && annotation.value.toolbarOpen)
const disabled = computed(() => applying.value || !toolbarActive.value)
const penAvailable = computed(() => toolbarActive.value && annotation.value.available)
const penDisabled = computed(() => applying.value || !penAvailable.value)
const widthOpen = ref(false)
const layingOutWidth = ref(false)
const widthDraft = ref(annotation.value.width)
const widthInput = ref<HTMLInputElement>()
const penColors = [
  { value: '#ff4d4f', name: '红色' }, { value: '#ffd43b', name: '黄色' }, { value: '#51cf66', name: '绿色' },
  { value: '#339af0', name: '蓝色' }, { value: '#cc5de8', name: '紫色' }, { value: '#ffffff', name: '白色' },
]
const statusMessage = computed(() => error.value || annotation.value.message
  || (annotation.value.available ? '' : '正在连接被控端标注服务…'))
let stopListening: (() => void) | undefined
let stopFocusListener: (() => void) | undefined
let mounted = true
let closeWidthAfterLayout = false

async function run(operation: (id: string) => Promise<SessionSnapshot>) {
  const id = session.value.id
  if (!id || disabled.value) return
  applying.value = true
  error.value = ''
  try {
    session.value = await operation(id)
  } catch (caught) {
    error.value = normalizeError(caught).message
  } finally {
    applying.value = false
  }
}

function apply(patch: SessionPatch) {
  return run(id => bridge.updateSession(id, patch))
}

async function layoutWidth(open: boolean) {
  if (layingOutWidth.value) {
    if (!open) closeWidthAfterLayout = true
    return
  }
  if (open === widthOpen.value || (open && penDisabled.value)) return
  const sessionId = session.value.id
  if (!sessionId) {
    widthOpen.value = false
    return
  }
  layingOutWidth.value = true
  try {
    await invoke('layout_annotation_width_picker', { sessionId, open })
    widthOpen.value = open
    if (open) {
      widthDraft.value = annotation.value.width
      await nextTick()
      widthInput.value?.focus({ preventScroll: true })
    }
  } catch (caught) {
    widthOpen.value = false
    error.value = normalizeError(caught).message
  } finally {
    layingOutWidth.value = false
    if (closeWidthAfterLayout) {
      closeWidthAfterLayout = false
      void layoutWidth(false)
    }
  }
}

async function changeWidth() {
  if (widthDraft.value !== annotation.value.width) {
    await apply({ kind: 'annotation', action: 'pen', width: widthDraft.value })
  }
  widthDraft.value = annotation.value.width
}

function dismissWidthOnPointer(event: PointerEvent) {
  if (event.target instanceof Element && !event.target.closest('[data-pen-width]')) {
    void layoutWidth(false)
  }
}

async function changeColor(event: Event) {
  const select = event.target as HTMLSelectElement
  await apply({ kind: 'annotation', action: 'pen', color: select.value })
  select.value = annotation.value.color
}

function handleEscape(event: KeyboardEvent) {
  if (event.key !== 'Escape' || event.defaultPrevented || event.ctrlKey || event.altKey || event.shiftKey || event.metaKey) return
  event.preventDefault()
  if (!event.repeat && !penDisabled.value) void apply({ kind: 'annotation', action: 'clear' })
}

watch(penAvailable, available => { if (!available) void layoutWidth(false) })

onMounted(async () => {
  globalThis.addEventListener('keydown', handleEscape)
  try {
    let received = false
    const unlisten = await bridge.listenSession(value => {
      received = true
      session.value = value
    })
    if (!mounted) {
      unlisten()
      return
    }
    stopListening = unlisten
    const initial = await bridge.session()
    if (mounted && !received) session.value = initial
    const unlistenFocus = await getCurrentWindow().onFocusChanged(({ payload: focused }) => {
      if (!focused) void layoutWidth(false)
    })
    if (mounted) stopFocusListener = unlistenFocus
    else unlistenFocus()
  } catch (caught) {
    error.value = normalizeError(caught).message
  }
})

onBeforeUnmount(() => {
  mounted = false
  globalThis.removeEventListener('keydown', handleEscape)
  stopListening?.()
  stopFocusListener?.()
})
</script>

<template>
  <section class="annotation-toolbar" :aria-busy="applying" aria-label="画笔工具栏" @pointerdown="dismissWidthOnPointer">
    <div v-if="widthOpen" id="annotation-width-picker" class="width-picker" data-pen-width>
      <input id="annotation-width-slider" ref="widthInput" v-model.number="widthDraft" type="range" min="1" max="12" step="1"
        aria-label="画笔粗细" :aria-valuetext="`${widthDraft} 像素`" :disabled="penDisabled" @change="changeWidth" />
      <output for="annotation-width-slider" aria-hidden="true">{{ widthDraft }} px</output>
    </div>
    <div class="toolbar-controls">
      <div class="tool-group" role="group" aria-label="观看工具">
        <button class="toolbar-button" aria-label="画笔" title="画笔（在画面中按住左键绘制）"
          :aria-pressed="annotation.tool === 'pen'" :disabled="penDisabled"
          @click="apply({ kind: 'annotation', action: 'pen' })"><Pencil :size="18" aria-hidden="true" /></button>
        <button class="toolbar-button" aria-label="拖拽画面" title="拖拽画面（按住左键平移）"
          :aria-pressed="annotation.tool === 'pan'" :disabled="disabled"
          @click="apply({ kind: 'annotation', action: 'pan' })"><Hand :size="18" aria-hidden="true" /></button>
      </div>
      <div class="tool-group" role="group" aria-label="画笔样式">
        <div class="swatches">
          <button v-for="color in penColors" :key="color.value" class="toolbar-button swatch"
            :aria-label="color.name" :aria-pressed="annotation.color === color.value" :title="color.name" :disabled="penDisabled"
            @click="apply({ kind: 'annotation', action: 'pen', color: color.value })">
            <span :style="{ backgroundColor: color.value }" aria-hidden="true" />
          </button>
        </div>
        <select class="color-picker" :value="annotation.color" aria-label="画笔颜色" title="画笔颜色"
          :disabled="penDisabled" @change="changeColor">
          <option v-for="color in penColors" :key="color.value" :value="color.value">{{ color.name }}</option>
        </select>
        <button type="button" class="toolbar-button width-button" data-pen-width aria-label="画笔粗细" title="画笔粗细"
          :aria-expanded="widthOpen" :aria-controls="widthOpen ? 'annotation-width-picker' : undefined"
          :disabled="penDisabled || layingOutWidth" @click="layoutWidth(!widthOpen)">
          <SlidersHorizontal :size="18" aria-hidden="true" />
        </button>
      </div>
      <div class="tool-group" role="group" aria-label="笔迹操作">
        <button class="toolbar-button" aria-label="撤销" title="撤销上一笔（画面中右键）" :disabled="penDisabled || !annotation.strokes"
          @click="apply({ kind: 'annotation', action: 'undo' })"><Undo2 :size="18" aria-hidden="true" /></button>
        <button class="toolbar-button" aria-label="清空标注" title="清空标注（Esc）" :disabled="penDisabled || !annotation.strokes"
          @click="apply({ kind: 'annotation', action: 'clear' })"><Trash2 :size="18" aria-hidden="true" /></button>
      </div>
      <div class="tool-group" role="group" aria-label="画面缩放">
        <button class="toolbar-button" aria-label="缩小画面" title="缩小画面（滚轮向下）" :disabled="disabled || annotation.zoom <= 0.5"
          @click="apply({ kind: 'view', action: 'zoomOut' })"><ZoomOut :size="18" aria-hidden="true" /></button>
        <span class="zoom">{{ Math.round(annotation.zoom * 100) }}%</span>
        <button class="toolbar-button" aria-label="放大画面" title="放大画面（滚轮向上）" :disabled="disabled || annotation.zoom >= 6"
          @click="apply({ kind: 'view', action: 'zoomIn' })"><ZoomIn :size="18" aria-hidden="true" /></button>
        <button class="toolbar-button" aria-label="还原默认" title="还原 100% 并居中" :disabled="disabled"
          @click="apply({ kind: 'view', action: 'reset' })"><RotateCcw :size="18" aria-hidden="true" /></button>
      </div>
    </div>
    <div class="tool-group toolbar-end">
      <button v-if="!annotation.available" class="toolbar-button retry-button" aria-label="重连标注"
        :title="[statusMessage, '点击重连标注'].join('\n')" :disabled="disabled"
        @click="apply({ kind: 'annotation', action: 'retry' })"><RefreshCw :size="18" aria-hidden="true" /></button>
      <span v-else-if="statusMessage" class="toolbar-button warning-icon" :title="statusMessage" aria-hidden="true">
        <CircleAlert :size="18" />
      </span>
      <button class="toolbar-button close-button" aria-label="关闭画笔工具" title="关闭画笔工具" :disabled="disabled"
        @click="run(id => bridge.setAnnotationToolbar(id, false))"><X :size="18" aria-hidden="true" /></button>
    </div>
    <span class="sr-only" role="status">{{ statusMessage }}</span>
  </section>
</template>

<style scoped>
.annotation-toolbar {
  position: absolute;
  inset: auto 3px 3px;
  height: min(44px, calc(100% - 6px));
  padding: 0 6px;
  border: 1px solid var(--line);
  border-radius: 10px;
  background: var(--surface);
  box-shadow: 0 2px 8px #14294140;
  color: var(--ink);
  font-size: var(--caption);
}
.annotation-toolbar, .toolbar-controls, .tool-group, .swatches {
  display: flex;
  align-items: center;
  gap: 4px;
}
.toolbar-controls {
  flex: 1;
  min-width: 0;
  max-height: 100%;
  padding-inline: 2px;
  overflow-x: auto;
  overflow-y: hidden;
  scrollbar-width: thin;
}
.toolbar-controls:not(:hover):not(:focus-within) { scrollbar-color: transparent transparent; }
.tool-group { flex-shrink: 0; }
.tool-group + .tool-group, .toolbar-end {
  border-left: 1px solid var(--line);
  padding-left: 6px;
}
.toolbar-button {
  display: grid;
  flex-shrink: 0;
  place-items: center;
  width: 32px;
  height: 32px;
  padding: 0;
  border-radius: 6px;
}
.toolbar-button:disabled { opacity: .6; cursor: not-allowed; }
.toolbar-button:enabled:active { background: var(--pressed); }
.toolbar-button:hover:enabled { background: var(--hover); }
.toolbar-button:focus-visible, .tool-group select:focus-visible { outline-offset: -2px; }
.toolbar-button[aria-pressed='true'], .width-button[aria-expanded='true'] { background: var(--accent-soft); color: var(--accent); }
.warning-icon, .retry-button { color: var(--warning); }
.close-button:hover:enabled { background: var(--danger-soft); color: var(--danger); }
.swatches { gap: 1px; }
.swatch { width: 24px; }
.swatch span {
  width: 15px;
  height: 15px;
  border: 1px solid #62728b80;
  border-radius: 50%;
}
.swatch[aria-pressed='true'] span { outline: 1px solid var(--accent); outline-offset: 2px; }
.tool-group select {
  height: 27px;
  width: 47px;
  min-width: 0;
  padding: 0 3px;
  font-size: var(--caption);
}
.tool-group .color-picker { display: none; }
.width-picker {
  position: absolute;
  left: 50%;
  bottom: calc(100% + 6px);
  transform: translateX(-50%);
  display: flex;
  align-items: center;
  gap: 8px;
  width: min(176px, calc(100% - 6px));
  height: 34px;
  padding: 0 9px;
  border: 1px solid var(--line);
  border-radius: 8px;
  background: var(--surface);
  box-shadow: 0 2px 5px #14294140;
  color: var(--ink);
  font-size: var(--caption);
}
.width-picker input { flex: 1; min-width: 0; width: 100%; margin: 0; }
.width-picker output { flex-shrink: 0; min-width: 34px; text-align: right; font-variant-numeric: tabular-nums; }
.zoom { min-width: 38px; color: var(--text); text-align: center; font-variant-numeric: tabular-nums; }
@media (max-width: 520px) {
  .annotation-toolbar { gap: 3px; padding-inline: 4px; }
  .toolbar-controls { gap: 2px; padding-inline: 0; }
  .tool-group { gap: 2px; }
  .tool-group + .tool-group, .toolbar-end { padding-left: 3px; }
  .toolbar-button { width: 28px; }
  .swatches { display: none; }
  .tool-group .color-picker { display: block; width: 49px; }
  .zoom { min-width: 34px; }
}
</style>
