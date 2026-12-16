<script setup lang="ts">
import { computed, reactive } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { ChevronDown, History, Monitor, MonitorUp, Moon, Network, PanelsTopLeft, RefreshCw, Settings, Star, Sun, Waypoints, X } from 'lucide-vue-next'
import logo from '../../src-tauri/icons/128x128.png'
import { onlineDeviceName } from '../domain'
import { useAppStore } from '../stores/app'

defineProps<{ hidden?: boolean; compact?: boolean }>()
const emit = defineEmits<{ close: [] }>()
const app = useAppStore()
const route = useRoute()
const router = useRouter()
const open = reactive({ devices: true, assistance: true, apps: true })
const devices = computed(() => [...app.onlineAccountDevices].sort((a, b) => Number(b.favorite) - Number(a.favorite)))
const assistance = [
  { id: 'assist', icon: PanelsTopLeft, label: '开始协助' },
  { id: 'direct', icon: Network, label: 'IP 直连' },
  { id: 'history', icon: History, label: '连接记录' },
  { id: 'favorites', icon: Star, label: '收藏设备' },
]
const apps = [
  { id: 'jiaoyue', icon: Waypoints, label: '皎月连' },
  { id: 'moonlight', icon: Moon, label: 'Moonlight' },
  { id: 'sunshine', icon: Sun, label: 'Sunshine' },
]
function visit(path: string) {
  emit('close')
  void router.push(path)
}
</script>

<template>
  <aside v-show="!hidden" class="sidebar" aria-label="主导航">
    <div class="sidebar-brand">
      <img :src="logo" alt="" width="29" height="29" />
      LL远程
      <button v-if="compact" class="plain-icon" aria-label="收起导航" @click="emit('close')"><X :size="18" /></button>
    </div>
    <nav class="sidebar-scroll" aria-label="功能导航">
      <button class="section-toggle" :aria-expanded="open.assistance" aria-controls="nav-assistance"
        @click="open.assistance = !open.assistance">远程协助<ChevronDown :size="14" /></button>
      <div v-show="open.assistance" id="nav-assistance">
        <button v-for="item in assistance" :key="item.id" class="nav-button"
          :aria-current="route.path.startsWith('/' + item.id) ? 'page' : undefined"
          @click="visit('/' + item.id)">
          <component :is="item.icon" class="icon" aria-hidden="true" />{{ item.label }}
        </button>
      </div>

      <div class="device-heading">
        <button class="section-toggle" :aria-expanded="open.devices" aria-controls="nav-devices" @click="open.devices = !open.devices">
          我的设备<span v-if="devices.length" aria-hidden="true">{{ devices.length }}</span><ChevronDown :size="14" />
        </button>
        <button v-if="app.snapshot.account.authenticated || app.snapshot.directoryRefreshFailed" class="plain-icon"
          aria-label="刷新皎月连设备" title="刷新皎月连设备" :disabled="app.loading"
          @click="open.devices = true; app.refresh()"><RefreshCw :size="14" /></button>
      </div>
      <div v-show="open.devices" id="nav-devices">
        <button v-for="device in devices" :key="device.id" class="device-button nav-button online"
          :aria-current="['device', 'quick-apps'].includes(String(route.name)) && route.params.id === device.id ? 'page' : undefined"
          :title="onlineDeviceName(device) + ' · ' + (device.note || '同账号在线设备')" @click="visit('/device/' + device.id)">
          <span class="device-icon" aria-hidden="true"><Monitor class="icon" /></span>
          <span class="device-nav-label">
            <span class="device-nav-name truncate">{{ onlineDeviceName(device) }}</span>
            <span v-if="device.note" class="device-nav-note truncate">{{ device.note }}</span>
          </span>
          <MonitorUp v-if="app.snapshot.session.stage === 'streaming' && app.snapshot.session.deviceId === device.id"
            class="active-stream" :size="15" aria-label="远控中" />
        </button>
        <template v-if="!devices.length && app.initialized">
          <p v-if="app.snapshot.directoryRefreshFailed" class="nav-empty">读取皎月连设备失败，请刷新重试</p>
          <p v-else-if="app.snapshot.account.authenticated" class="nav-empty">暂无同账号在线设备</p>
          <button v-if="!app.snapshot.account.authenticated" class="nav-button login-link" @click="visit('/login')">登录后查看在线设备</button>
        </template>
      </div>

      <button class="section-toggle" :aria-expanded="open.apps" aria-controls="nav-apps" @click="open.apps = !open.apps">
        应用功能<ChevronDown :size="14" />
      </button>
      <div v-show="open.apps" id="nav-apps">
        <button v-for="engine in apps" :key="engine.id" class="nav-button"
          :aria-current="route.name === 'apps' && route.params.app === engine.id ? 'page' : undefined"
          @click="visit('/app/' + engine.id)">
          <component :is="engine.icon" class="icon" aria-hidden="true" />{{ engine.label }}
        </button>
      </div>
    </nav>
    <slot />
    <div class="footer-nav">
      <button class="nav-button" :aria-current="route.name === 'settings' ? 'page' : undefined" @click="visit('/settings')">
        <Settings class="icon" />设置
        <span v-if="app.initialized" aria-hidden="true" class="version">v{{ app.snapshot.version }}</span>
      </button>
    </div>
  </aside>
</template>

<style scoped>
.sidebar {
  display: flex;
  flex-direction: column;
  height: 100%;
  min-width: 0;
  min-height: 0;
  background: var(--surface);
  border-right: 1px solid var(--line);
}
.sidebar-brand {
  display: flex;
  align-items: center;
  gap: 10px;
  height: var(--bar-height);
  padding-inline: 21px;
  flex: none;
  font-size: 18px;
  font-weight: 650;
  letter-spacing: -.03em;
}
.sidebar-brand button, .section-toggle svg, .version { margin-left: auto; }
.sidebar-scroll {
  flex: 1;
  min-height: 0;
  overflow-y: auto;
  padding: 8px 12px 16px;
  scrollbar-width: thin;
}
.section-toggle, .nav-button {
  display: flex;
  align-items: center;
  width: 100%;
  text-align: left;
  border-radius: var(--radius);
  color: var(--text);
}
.section-toggle {
  gap: 6px;
  padding: 6px 10px;
  margin-bottom: 4px;
  font-size: var(--caption);
  color: var(--muted);
  font-weight: var(--medium);
}
.section-toggle span { font-variant-numeric: tabular-nums; }
.device-heading { display: flex; align-items: center; margin-bottom: 4px; }
.device-heading .section-toggle { flex: 1; margin-bottom: 0; }
.device-heading .plain-icon { color: var(--muted); }
.device-heading, .section-toggle:not(:first-child) { margin-top: 18px; }
.section-toggle svg { transition: transform var(--fast); }
.section-toggle[aria-expanded=false] svg { transform: rotate(-90deg); }
.section-toggle:hover, .nav-button:hover { background: var(--hover); color: var(--ink); }
.section-toggle:active, .nav-button:active { background: var(--pressed); }
.nav-button { min-height: 40px; gap: 12px; padding: 7px 12px; }
.nav-button + .nav-button { margin-top: 2px; }
.nav-button > svg, .device-icon { color: var(--muted); }
.nav-button[aria-current] { color: var(--accent); background: var(--accent-soft); font-weight: var(--strong); }
.nav-button[aria-current] > svg, .nav-button[aria-current] .device-icon, .nav-button .active-stream { color: var(--accent); }
.device-icon { position: relative; display: inline-flex; }
.device-icon::after {
  position: absolute; right: -3px; bottom: 0; content: ""; width: 7px; height: 7px;
  background: var(--positive-dot); border-radius: 50%; border: 1.5px solid var(--surface);
}
.device-nav-label { display: grid; flex: 1; min-width: 0; }
.device-nav-note, .nav-empty, .version { color: var(--muted); font-size: var(--caption); font-weight: normal; }
.nav-empty { padding: 7px 10px; }
.login-link { font-size: var(--small); color: var(--accent); }
.footer-nav { flex: none; padding: 10px 12px; border-top: 1px solid var(--divider); }
@media (max-height: 690px) {
  .sidebar-scroll { padding-block: 4px; }
  .device-heading, .section-toggle:not(:first-child) { margin-top: 8px; }
  .nav-button { min-height: 35px; padding-block: 5px; }
  .footer-nav { padding-block: 6px; }
}
</style>
