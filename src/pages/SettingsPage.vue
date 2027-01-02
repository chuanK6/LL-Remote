<script setup lang="ts">
import { ref, watch } from 'vue'
import { FolderOpen, SlidersHorizontal, HardDrive, Monitor, MonitorCog } from 'lucide-vue-next'
import SaveStatus from '../components/SaveStatus.vue'
import { useRoute, useRouter } from 'vue-router'
import { bridge, native } from '../bridge'
import { useAppStore } from '../stores/app'
import { useUpdatesStore } from '../stores/updates'
import type { GeneralPreferences } from '../types'
import { ROLE_SWITCH_DESCRIPTION } from '../role-switch'
import PageHeading from '../components/PageHeading.vue'
import SettingRow from '../components/SettingRow.vue'
import ToggleSwitch from '../components/ToggleSwitch.vue'
import ShortcutSettings from '../components/ShortcutSettings.vue'
import VirtualDisplaySettings from '../components/VirtualDisplaySettings.vue'

const app = useAppStore()
const updates = useUpdatesStore()
const router = useRouter()
const categories = [
  { id: 'general', label: '通用', icon: SlidersHorizontal, detail: '启动、共享与账号' },
  { id: 'remote', label: '远控', icon: MonitorCog, detail: '接入、连接与快捷键' },
  { id: 'display', label: '电源与屏幕', icon: Monitor, detail: '休眠、常亮与虚拟显示器' },
  { id: 'components', label: '组件与存储', icon: HardDrive, detail: '运行环境与数据目录' },
] as const
type Category = typeof categories[number]['id']
const route = useRoute()
const selected = ref<Category>(categories.find(item => item.id === (route.query.section || app.settingsCategory))?.id || 'general')
watch(selected, id => { app.settingsCategory = id }, { immediate: true })
function moveCategory(event: KeyboardEvent, index: number) {
  let next = index
  if (event.key === 'ArrowRight') next = (index + 1) % categories.length
  else if (event.key === 'ArrowLeft') next = (index + categories.length - 1) % categories.length
  else if (event.key === 'Home') next = 0
  else if (event.key === 'End') next = categories.length - 1
  else return
  event.preventDefault()
  selected.value = categories[next]!.id
  document.getElementById(`settings-tab-${selected.value}`)?.focus()
}

function save(key: keyof GeneralPreferences, value: boolean) {
  return app.saveSetting(() => bridge.savePreferences({ [key]: value }))
}
</script>

<template>
  <PageHeading title="设置"><SaveStatus /></PageHeading>
  <div class="settings-tabs" role="tablist" aria-label="设置类别">
    <button v-for="(category, index) in categories" :id="`settings-tab-${category.id}`" :key="category.id"
      type="button" role="tab" :aria-selected="selected === category.id" :aria-controls="`settings-panel-${category.id}`"
      :title="category.detail" :tabindex="selected === category.id ? 0 : -1" :class="{ active: selected === category.id }"
      @click="selected = category.id" @keydown="moveCategory($event, index)">
      <component :is="category.icon" :size="17" aria-hidden="true" />{{ category.label }}
    </button>
  </div>
  <div id="settings-panel-general" role="tabpanel" aria-labelledby="settings-tab-general" tabindex="0" v-show="selected === 'general'" class="settings-groups settings-panel">
  <section class="page-section">
    <h2>启动与托盘</h2>
    <SettingRow label="开机自启动" detail="当前 Windows 用户登录后在托盘启动 LL远程。">
      <ToggleSwitch :model-value="app.snapshot.preferences.autostart" label="开机自启动" :disabled="!native || app.loading" @update:model-value="save('autostart', $event)"/>
    </SettingRow>
    <SettingRow label="关闭窗口进入托盘" detail="通过托盘菜单可以完全退出。">
      <ToggleSwitch :model-value="app.snapshot.preferences.keepRunningInTrayOnClose" label="关闭窗口进入托盘" :disabled="app.loading" @update:model-value="save('keepRunningInTrayOnClose', $event)"/>
    </SettingRow>
  </section>
  <section class="page-section">
    <h2>远控共享</h2>
    <SettingRow label="接受剪贴板共享" detail="普通远控连接后自动双向同步新复制的文字和图片，可能包含密码。任一端关闭即可停止同步。">
      <ToggleSwitch :model-value="app.snapshot.preferences.acceptClipboard" label="接受剪贴板共享" :disabled="app.loading" @update:model-value="save('acceptClipboard', $event)"/>
    </SettingRow>
    <SettingRow label="接受文件传输" detail="本机被控时，已配对的控制端可直接浏览本地磁盘、桌面和文档，上传或下载文件，无需再次确认。">
      <ToggleSwitch :model-value="app.snapshot.preferences.acceptFileTransfer" label="接受文件传输" :disabled="app.loading" @update:model-value="save('acceptFileTransfer', $event)"/>
    </SettingRow>
  </section>
  <section class="page-section">
    <h2>账号与登录</h2>
    <SettingRow label="记住账号登录" detail="登录凭据由当前 Windows 用户加密保存。">
      <ToggleSwitch :model-value="app.snapshot.preferences.rememberLogin" label="记住账号登录" :disabled="app.loading" @update:model-value="save('rememberLogin', $event)"/>
    </SettingRow>
    <SettingRow v-if="app.needsOnboarding" label="初次引导"><button class="tiny-button" @click="router.push(app.onboardingPath)">完成首次连接 →</button></SettingRow>
  </section>
  </div>
  <div id="settings-panel-remote" role="tabpanel" aria-labelledby="settings-tab-remote" tabindex="0" v-show="selected === 'remote'" class="settings-groups settings-panel remote-settings">
  <section class="page-section">
    <h2>本机接受控制</h2>
    <SettingRow label="自动切换角色" :detail="ROLE_SWITCH_DESCRIPTION">
      <ToggleSwitch :model-value="app.snapshot.preferences.automaticRoleSwitch" label="自动切换角色" :disabled="!native || app.loading" @update:model-value="save('automaticRoleSwitch', $event)"/>
    </SettingRow>
    <SettingRow label="始终接受控制" :detail="app.snapshot.preferences.alwaysAcceptControl ? (app.snapshot.preferences.acceptControl && app.snapshot.account.serverRunning ? '已保存 · 本机正在接受控制' : '已保存 · 本机接受控制当前未开启') : '启动 LL远程时，使用已保存的账号和连接密码开启接受控制。'">
      <ToggleSwitch :model-value="app.snapshot.preferences.alwaysAcceptControl" label="始终接受控制" :disabled="!native || app.loading" @update:model-value="save('alwaysAcceptControl', $event)"/>
    </SettingRow>
    <div class="related-links">
      <button class="tiny-button" @click="router.push('/assist')">查看本机连接信息 →</button>
      <button class="tiny-button" @click="router.push('/setup')">设置 / 验证 Sunshine 账号 →</button>
    </div>
  </section>
  <section class="page-section">
    <h2>控制其他电脑</h2>
    <SettingRow label="网络抖动重试" detail="有次数上限，可取消。">
      <ToggleSwitch :model-value="app.snapshot.preferences.autoRetry" label="网络抖动重试" :disabled="app.loading" @update:model-value="save('autoRetry', $event)"/>
    </SettingRow>
    <SettingRow label="远控悬浮球">
      <ToggleSwitch :model-value="app.snapshot.preferences.showFloatBall" label="远控悬浮球" :disabled="app.loading" @update:model-value="save('showFloatBall', $event)"/>
    </SettingRow>
  </section>
  <ShortcutSettings />
  </div>
  <div id="settings-panel-display" role="tabpanel" aria-labelledby="settings-tab-display" tabindex="0" v-show="selected === 'display'" class="settings-groups settings-panel">
  <section class="page-section">
    <h2>电源与屏幕</h2>
    <SettingRow label="防止电脑自动休眠" :detail="`运行及托盘期间有效。当前状态：${app.snapshot.powerStatus}`">
      <ToggleSwitch :model-value="app.snapshot.preferences.preventSleep" label="防止电脑自动休眠" :disabled="!native || app.loading" @update:model-value="save('preventSleep', $event)"/>
    </SettingRow>
    <SettingRow label="保持显示器常亮" detail="临时关闭 Windows 的空闲和锁屏显示超时。关闭此项或完全退出时恢复。远控时请在被控电脑开启。">
      <ToggleSwitch :model-value="app.snapshot.preferences.keepDisplayAwake" label="保持显示器常亮" :disabled="!native || app.loading" @update:model-value="save('keepDisplayAwake', $event)"/>
    </SettingRow>
    <VirtualDisplaySettings />
  </section>
  </div>
  <div id="settings-panel-components" role="tabpanel" aria-labelledby="settings-tab-components" tabindex="0" v-show="selected === 'components'" class="settings-groups settings-panel">
  <section class="page-section">
    <h2>组件与存储</h2>
    <SettingRow label="复用已有环境" detail="重新启动后优先复用正在运行的内核与服务。">
      <ToggleSwitch :model-value="app.snapshot.preferences.reuseExisting" label="复用已有环境" :disabled="app.loading" @update:model-value="save('reuseExisting', $event)"/>
    </SettingRow>
    <SettingRow label="LL远程版本">
      <span class="value-text">{{ app.snapshot.version }}</span>
      <button v-if="native" class="tiny-button" @click="updates.check(true)">检查更新</button>
    </SettingRow>
    <SettingRow label="运行方式"><span class="value-text">{{ app.snapshot.portable ? '便携目录版' : 'Windows 安装版' }}</span></SettingRow>
    <SettingRow label="内核状态"><button class="tiny-button" @click="router.push('/diagnostics')">查看组件诊断 →</button></SettingRow>
    <SettingRow v-if="app.snapshot.dataDirectory" label="数据目录"><span class="path-text">{{ app.snapshot.dataDirectory }}</span></SettingRow>
    <SettingRow label="运行日志">
      <button class="tiny-button" :disabled="!native" @click="app.run(() => bridge.openAdvanced('logs'))">
        <FolderOpen :size="14" aria-hidden="true" /> 打开日志目录
      </button>
    </SettingRow>
  </section>
  </div>

</template>

<style scoped>
.settings-tabs {
  display: flex; align-items: stretch; gap: clamp(8px, 3cqw, 32px);
  border-bottom: 1px solid var(--line); margin-bottom: var(--gap);
}
.settings-tabs button {
  position: relative;
  display: inline-flex; align-items: center; justify-content: center;
  gap: 8px; min-height: 40px; padding: 0 6px 8px;
  color: var(--muted); border-radius: var(--radius-sm) var(--radius-sm) 0 0;
}
.settings-tabs button:hover { color: var(--ink); background: var(--hover); }
.settings-tabs button.active { color: var(--accent); font-weight: var(--strong); }
.settings-tabs button.active::after {
  content: ""; position: absolute; inset: auto 0 -1px;
  height: 3px; background: var(--accent); border-radius: 2px;
}
.settings-panel { outline-offset: 4px; border-radius: var(--radius-lg); }
.settings-panel :deep(.setting-row) { padding-block: 10px; min-height: 48px; }
.settings-panel :deep(.page-section) { padding-block: 15px 6px; }
.related-links { display: flex; align-items: center; flex-wrap: wrap; gap: 4px; margin-left: -8px; padding-block: 8px; }
@container content (min-width: 760px) {
  .remote-settings { grid-template-columns: minmax(0, 1.16fr) minmax(0, 1fr); }
  .remote-settings > :last-child { grid-column: 1 / -1; }
}
@container content (max-width: 500px) {
  .settings-tabs { justify-content: space-between; gap: 2px; }
  .settings-tabs button { font-size: var(--small); padding-inline: 4px; }
  .settings-tabs svg { display: none; }
}
</style>
