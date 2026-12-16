<script setup lang="ts">
import { nextTick, onBeforeUnmount, onMounted, ref } from 'vue'
import { open } from '@tauri-apps/plugin-dialog'
import { X } from 'lucide-vue-next'
import { bridge, native } from '../bridge'
import { deviceName, normalizeError, onlineDeviceName } from '../domain'
import { useAppStore } from '../stores/app'
import type { Device } from '../types'
import DeviceWallpaper from './DeviceWallpaper.vue'
import FeedbackMessage from './FeedbackMessage.vue'
const props = defineProps<{ device: Device }>()
const emit = defineEmits<{ close: [] }>()
const app = useAppStore()
const dialog = ref<HTMLDialogElement>()
const nameInput = ref<HTMLInputElement>()
const name = ref(deviceName(props.device))
const note = ref(props.device.note)
const wallpaperPath = ref<string | null>(null)
const resetWallpaper = ref(false)
const imagePreview = ref('')
const imageName = ref('')
const loading = ref(false)
const readingImage = ref(false)
const error = ref('')
const previousFocus = document.activeElement as HTMLElement | null
let objectUrl: string | undefined
let imageRequest = 0

function close() { if (!loading.value) emit('close') }
async function chooseWallpaper() {
  if (!native) { document.getElementById('previewWallpaperInput')?.click(); return }
  const request = ++imageRequest
  readingImage.value = true; error.value = ''
  try {
    const path = await open({ multiple: false, directory: false, filters: [{ name: '图片（不超过 5 MB）', extensions: ['png', 'jpg', 'jpeg', 'webp'] }] })
    if (!path || typeof path !== 'string' || request !== imageRequest) return
    // Commit the draft only after validation; a rejected file keeps the old image.
    const preview = await bridge.previewWallpaper(path)
    if (request !== imageRequest) return
    wallpaperPath.value = path; resetWallpaper.value = false
    imagePreview.value = preview; imageName.value = path.split(/[\\/]/).at(-1) || ''
  } catch (caught) {
    if (request === imageRequest) error.value = normalizeError(caught).message
  } finally {
    if (request === imageRequest) readingImage.value = false
  }
}
function previewFile(event: Event) {
  const field = event.target as HTMLInputElement
  const file = field.files?.[0]
  if (!file) return
  field.value = ''
  if (!['image/png', 'image/jpeg', 'image/webp'].includes(file.type) || file.size > 5 * 1024 * 1024) { error.value = '请选择不超过 5 MB 的 PNG、JPEG 或 WebP 图片。'; return }
  error.value = ''
  if (objectUrl) URL.revokeObjectURL(objectUrl)
  objectUrl = URL.createObjectURL(file); imagePreview.value = objectUrl; imageName.value = file.name; resetWallpaper.value = false
}
function restoreDefault() { imageRequest++; readingImage.value = false; error.value = ''; resetWallpaper.value = true; wallpaperPath.value = null; imagePreview.value = ''; imageName.value = '' }
async function save() {
  if (loading.value || readingImage.value) return
  if (!name.value.trim() || Array.from(name.value.trim()).length > 64) { error.value = '设备名称须为 1–64 个字符。'; return }
  loading.value = true; error.value = ''
  try {
    app.apply(await bridge.editDevice({ deviceId: props.device.id, displayName: name.value.trim(), favorite: props.device.favorite, note: note.value, wallpaperPath: wallpaperPath.value, resetWallpaper: resetWallpaper.value }))
    emit('close'); app.tell('设备设置已保存。')
  } catch (caught) { error.value = normalizeError(caught).message } finally { loading.value = false }
}
onMounted(async () => {
  dialog.value?.showModal()
  await nextTick()
  nameInput.value?.focus()
})
onBeforeUnmount(() => {
  imageRequest++
  dialog.value?.close()
  previousFocus?.focus({ preventScroll: true })
  if (objectUrl) URL.revokeObjectURL(objectUrl)
})
</script>

<template>
  <dialog ref="dialog" class="app-dialog device-editor" aria-labelledby="deviceEditorTitle" @cancel.prevent="close">
    <div class="panel-header-row">
      <h2 id="deviceEditorTitle">编辑设备</h2>
      <button type="button" class="plain-icon" aria-label="关闭设备编辑弹窗" :disabled="loading" @click="close"><X :size="19" /></button>
    </div>
    <form @submit.prevent="save">
      <p v-if="device.accountOnline" class="setting-detail">皎月连主机名 {{ device.accountHostName || onlineDeviceName(device) }}</p>
      <div class="editor-fields">
        <div>
          <label class="form-label" for="editorName">{{ device.accountOnline ? '本机显示名称' : '设备名称' }}</label>
          <input id="editorName" ref="nameInput" v-model="name" class="text-input" maxlength="64" required autofocus autocomplete="off"/>
        </div>
        <div>
          <label class="form-label" for="editorNote">备注</label>
          <input id="editorNote" v-model="note" class="text-input" maxlength="256" :placeholder="device.accountOnline ? '显示在皎月连主机名下方' : '仅保存在本机'"/>
        </div>
      </div>
      <div class="form-label">设备壁纸</div>
      <div class="wallpaper-picker">
        <div class="editor-wallpaper-preview">
          <img v-if="imagePreview" :src="imagePreview" alt="壁纸预览"/>
          <DeviceWallpaper v-else :path="resetWallpaper ? null : device.wallpaper"/>
        </div>
        <div class="wallpaper-actions">
          <button type="button" class="secondary" :disabled="loading || readingImage" @click="chooseWallpaper">更换壁纸</button>
          <button type="button" class="tiny-button" :disabled="loading" @click="restoreDefault">恢复默认</button>
        </div>
      </div>
      <div class="image-description">
        <span class="truncate" :title="imageName">{{ imageName || (resetWallpaper || !device.wallpaper ? '默认壁纸' : '已保存的壁纸') }}</span>
        <span>PNG、JPEG 或 WebP，最大 5 MB</span>
      </div>
      <input v-if="!native" id="previewWallpaperInput" type="file" accept="image/png,image/jpeg,image/webp" hidden @change="previewFile"/>
      <FeedbackMessage v-if="wallpaperPath" message="已选择图片，保存后应用到此设备。"/>
      <FeedbackMessage :message="error" kind="error"/>
      <div class="page-actions">
        <button class="secondary" type="button" :disabled="loading" @click="close">取消</button>
        <button class="primary" type="submit" :disabled="loading || readingImage">{{ readingImage ? '正在读取图片…' : loading ? '正在保存…' : '保存' }}</button>
      </div>
    </form>
  </dialog>
</template>

<style scoped>
.device-editor { width: min(484px, calc(100vw - 32px)); }
.wallpaper-picker { display: grid; grid-template-columns: minmax(0, 1fr) auto; gap: var(--gap); align-items: center; }
.editor-wallpaper-preview { height: clamp(90px, 14vh, 122px); overflow: hidden; border-radius: var(--radius); }
.editor-wallpaper-preview > img { display: block; width: 100%; height: 100%; object-fit: cover; }
.wallpaper-actions { display: grid; gap: 4px; }
.image-description { display: flex; justify-content: space-between; gap: 8px; color: var(--muted); font-size: var(--caption); margin-top: 8px; }
.image-description span:last-child { flex: none; }
@media (max-height: 560px) and (min-width: 520px) {
  .device-editor { width: min(560px, calc(100vw - 32px)); }
  .editor-fields { display: grid; grid-template-columns: 1fr 1fr; gap: var(--gap); }
  .device-editor p { margin-top: 2px; }
  .form-label { margin-block: 6px 4px; }
  .editor-wallpaper-preview { height: 76px; }
  .image-description { margin-top: 4px; }
  .device-editor .page-actions { margin-top: 6px; padding-block: 8px; }
}
</style>
