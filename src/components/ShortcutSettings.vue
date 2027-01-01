<script setup lang="ts">
import { computed, nextTick, ref } from 'vue'
import { Keyboard, Plus, RotateCcw, Trash2 } from 'lucide-vue-next'
import { bridge } from '../bridge'
import {
  defaultShortcuts, formatShortcut, readShortcut, shortcutActions, shortcutConflict, shortcutItems,
  type Shortcut, type ShortcutAction, type Shortcuts,
} from '../shortcuts'
import { useAppStore } from '../stores/app'
import ConfirmDialog from './ConfirmDialog.vue'
import SettingRow from './SettingRow.vue'
import FeedbackMessage from './FeedbackMessage.vue'
import SelectValue from './SelectValue'

const app = useAppStore()
const defaults = defaultShortcuts()
const bindings = computed(() => app.snapshot.preferences.shortcuts)
const assigned = computed(() => shortcutActions.flatMap(action => {
  const binding = bindings.value[action]
  return binding ? [{ action, binding, ...shortcutItems[action] }] : []
}))
const available = computed(() => shortcutActions.filter(action => !bindings.value[action]))
const groups = computed(() => Array.from(new Set(available.value.map(action => shortcutItems[action].group)),
  group => ({ group, actions: available.value.filter(action => shortcutItems[action].group === group) })))
const confirmDefault = ref(false)
const dialog = ref<HTMLDialogElement>()
const recorder = ref<HTMLButtonElement>()
const editing = ref(false)
const adding = ref(false)
const action = ref<ShortcutAction>('fullscreen')
const draft = ref<Shortcut>()
const invalid = ref('')
const saveError = ref('')
const rowError = ref('')
const conflict = computed(() => draft.value ? shortcutConflict(bindings.value, action.value, draft.value) : '')
const unchanged = computed(() => {
  const current = bindings.value[action.value]
  return current && draft.value && formatShortcut(current) === formatShortcut(draft.value)
})

async function edit(selected?: ShortcutAction) {
  const target = selected ?? available.value[0]
  if (!target || app.loading) return
  adding.value = !selected
  action.value = target
  draft.value = bindings.value[target]
  rowError.value = invalid.value = saveError.value = ''
  editing.value = true
  await nextTick()
  dialog.value?.showModal()
  if (selected) recorder.value?.focus()
}

function changeAction() {
  draft.value = undefined
  invalid.value = saveError.value = ''
  recorder.value?.focus()
}

function capture(event: KeyboardEvent) {
  if (event.target === recorder.value && event.key === 'Enter' && draft.value) {
    event.preventDefault()
    submit()
    return
  }
  if (event.key === 'Tab' || event.key === 'Escape' || event.key === 'Enter') return
  if (event.target !== recorder.value && !event.ctrlKey && !event.altKey && !/^F\d+$/.test(event.key)) return
  event.preventDefault()
  event.stopPropagation()
  if (app.loading || event.repeat || ['Control', 'Alt', 'Shift'].includes(event.key)) return
  const shortcut = readShortcut(event)
  saveError.value = ''
  draft.value = shortcut ?? undefined
  invalid.value = shortcut ? '' : '按键无效，请换一个组合。'
}

async function save(shortcuts: Shortcuts) {
  rowError.value = saveError.value = ''
  const snapshot = await app.run(() => bridge.saveShortcuts(shortcuts))
  if (!snapshot) {
    if (dialog.value?.open || confirmDefault.value) saveError.value = app.error?.message || '未保存，请重试。'
    return
  }
  app.apply(snapshot)
  dialog.value?.close()
  confirmDefault.value = false
  app.tell('快捷键已保存。')
}

function submit() {
  if (app.loading || !draft.value || unchanged.value || conflict.value || invalid.value) return
  if (adding.value && bindings.value[action.value]) {
    invalid.value = '此功能已设置快捷键，请重新选择。'
    return
  }
  void save({ ...bindings.value, [action.value]: draft.value })
}

function reset(selected: ShortcutAction) {
  const next = { ...bindings.value }
  const original = defaults[selected]
  if (original) {
    const error = shortcutConflict(next, selected, original)
    if (error) { rowError.value = '无法重置「' + shortcutItems[selected].label + '」。' + error; return }
    next[selected] = original
  } else delete next[selected]
  void save(next)
}
</script>

<template>
  <section class="page-section shortcuts">
    <div class="panel-header-row">
      <h2>快捷键</h2>
      <button type="button" class="small-button" :disabled="app.loading || !available.length" @click="edit()">
        <Plus :size="15" aria-hidden="true" />添加快捷键
      </button>
    </div>
    <p class="setting-detail">在 LL远程主界面或远控窗口中使用。点击按键组合即可修改。</p>
    <FeedbackMessage v-if="rowError" kind="warning" :message="rowError" />
    <SettingRow v-for="item in assigned" :key="item.action" :label="item.label" :detail="item.detail">
      <button type="button" class="secondary shortcut-button" :disabled="app.loading"
        :aria-label="'更改' + item.label + '快捷键'" @click="edit(item.action)">
        {{ formatShortcut(item.binding) }}
      </button>
      <button v-if="defaults[item.action]" type="button" class="tiny-button reset-action" :aria-label="'重置' + item.label + '快捷键'"
        :title="'恢复为 ' + formatShortcut(defaults[item.action]!)"
        :disabled="app.loading || formatShortcut(item.binding) === formatShortcut(defaults[item.action]!)" @click="reset(item.action)">
        <RotateCcw :size="14" aria-hidden="true" />重置
      </button>
      <button v-else type="button" class="tiny-button destructive" :aria-label="'移除' + item.label + '快捷键'"
        title="恢复为未绑定" :disabled="app.loading" @click="reset(item.action)">
        <Trash2 :size="14" aria-hidden="true" />移除
      </button>
    </SettingRow>
    <div class="shortcut-footer">
      <button type="button" class="tiny-button" :disabled="app.loading" @click="saveError = ''; confirmDefault = true">全部恢复默认</button>
    </div>
    <dialog v-if="editing" ref="dialog" class="app-dialog shortcut-editor" aria-labelledby="shortcutEditorTitle" @keydown="capture"
      @close="editing = false" @cancel="app.loading && $event.preventDefault()">
      <form @submit.prevent="submit">
        <h2 id="shortcutEditorTitle" class="panel-title">
          <Keyboard :size="21" aria-hidden="true" />{{ adding ? '添加快捷键' : '修改快捷键' }}
        </h2>
        <template v-if="adding">
          <label class="form-label" for="shortcutAction">功能</label>
          <select id="shortcutAction" v-model="action" autofocus :disabled="app.loading" @change="changeAction">
            <SelectValue />
            <optgroup v-for="group in groups" :key="group.group" :label="group.group">
              <option v-for="value in group.actions" :key="value" :value="value">{{ shortcutItems[value].label }}</option>
            </optgroup>
          </select>
        </template>
        <h3 v-else>{{ shortcutItems[action].label }}</h3>
        <p class="setting-detail">{{ shortcutItems[action].detail }}</p>
        <label class="form-label" for="shortcutRecorder">快捷键</label>
        <button id="shortcutRecorder" ref="recorder" type="button" class="secondary recorder" :disabled="app.loading"
          aria-label="录制快捷键" aria-describedby="shortcutHint" @click="draft = undefined; invalid = saveError = ''">
          {{ draft ? formatShortcut(draft) : '请按下快捷键' }}
        </button>
        <p id="shortcutHint" class="setting-detail">用 Ctrl、Alt 或 Shift 搭配字母、数字或 F1–F12。功能键也可单独使用。按 Esc 取消。</p>
        <FeedbackMessage :message="invalid || conflict || saveError" kind="error" />
        <div class="page-actions">
          <button class="secondary" type="button" :disabled="app.loading" @click="dialog?.close()">取消</button>
          <button class="primary" type="submit" :disabled="app.loading || !draft || !!conflict || !!invalid || unchanged">
            {{ app.loading ? '正在保存…' : '保存' }}
          </button>
        </div>
      </form>
    </dialog>
    <ConfirmDialog v-if="confirmDefault" title="恢复全部默认快捷键？" confirm="恢复默认" :busy="app.loading"
      @cancel="confirmDefault = false" @confirm="save(defaultShortcuts())">
      鼠标切换、退出远控和显示器常亮将恢复为默认组合。你添加的其他快捷键将被移除。
      <span v-if="saveError" role="alert">{{ saveError }}</span>
    </ConfirmDialog>
  </section>
</template>

<style scoped>
.panel-header-row h2 { margin: 0; }
.shortcuts > .setting-detail { margin: 4px 0 8px; }
.shortcut-button { font: var(--small) var(--mono); background: var(--subtle); min-width: min(205px, 100%); }
.reset-action:disabled { color: var(--quiet); }
.shortcut-footer { display: flex; justify-content: flex-end; padding-top: 7px; border-top: 1px solid var(--divider); }
.shortcut-editor h3 { margin-top: 18px; }
.shortcut-editor .setting-detail { margin-top: 6px; }
.recorder { width: 100%; min-height: 44px; border-style: dashed; color: var(--accent); background: var(--subtle); }
.recorder:focus { border-color: var(--focus); background: var(--accent-soft); }
@container content (max-width: 570px) {
  .shortcut-button { min-width: 0; flex: 1; }
}
</style>
