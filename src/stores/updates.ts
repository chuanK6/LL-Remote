import { defineStore } from 'pinia'
import { ref } from 'vue'
import { bridge } from '../bridge'
import { normalizeError } from '../domain'
import type { UpdateInfo } from '../types'

export const useUpdatesStore = defineStore('updates', () => {
  const latest = ref<UpdateInfo | null>(null)
  const open = ref(false)
  const checking = ref(false)
  const failure = ref('')

  async function check(show = false) {
    if (show) open.value = true
    if (checking.value) return
    checking.value = true
    failure.value = ''
    try {
      latest.value = await bridge.checkForUpdate()
    } catch (error) {
      failure.value = normalizeError(error).message
    } finally {
      checking.value = false
    }
  }

  return { latest, open, checking, failure, check }
})
