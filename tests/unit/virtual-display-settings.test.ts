import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { flushPromises, mount, type VueWrapper } from '@vue/test-utils'
import { createPinia, setActivePinia } from 'pinia'
import { bridge } from '../../src/bridge'
import { useAppStore } from '../../src/stores/app'
import { emptySnapshot, type AppSnapshot } from '../../src/types'
import VirtualDisplaySettings from '../../src/components/VirtualDisplaySettings.vue'

const environment = vi.hoisted(() => ({ native: true }))
vi.mock('../../src/bridge', () => ({
  get native() { return environment.native },
  bridge: { setVirtualDisplay: vi.fn(), restoreRetainedDisplay: vi.fn() },
}))

let wrapper: VueWrapper | undefined

beforeEach(() => { vi.resetAllMocks(); environment.native = true })
afterEach(() => { wrapper?.unmount(); wrapper = undefined })

function fixture(installed = true) {
  const snapshot = emptySnapshot()
  Object.assign(snapshot.preferences, { virtualDisplay: false, virtualDisplayWidth: 1920, virtualDisplayHeight: 1080, virtualDisplayRefreshRate: 60 })
  snapshot.virtualDisplay = {
    driverInstalled: installed, driverManaged: installed, active: false, recoveryPending: false,
    status: '', error: null, width: 1920, height: 1080, refreshRate: 60,
  }
  return snapshot
}

function render(snapshot = fixture()) {
  const pinia = createPinia()
  setActivePinia(pinia)
  const app = useAppStore()
  app.apply(snapshot)
  wrapper = mount(VirtualDisplaySettings, { global: { plugins: [pinia] } })
  return { app, page: wrapper }
}

describe('内置虚拟显示器', () => {
  it('分别显示当前运行状态和 Windows 重启禁用回读结果', async () => {
    const snapshot = fixture()
    Object.assign(snapshot.virtualDisplay!, { compatibleDeviceCount: 1, deviceEnabled: true, bootDisabled: true })
    const { page, app } = render(snapshot)
    expect(page.text()).toContain('设备已启用')
    expect(page.text()).toContain('已确认 Windows 重启时禁用')
    app.snapshot.virtualDisplay!.bootDisabled = null
    await flushPromises()
    expect(page.text()).toContain('未确认重启时禁用')
    expect(page.text()).not.toContain('已确认 Windows 重启时禁用')
  })

  it('重装后单独恢复已确认的旧设备，不改新版开关，停用后复用', async () => {
    const snapshot = fixture()
    Object.assign(snapshot.virtualDisplay!, { compatibleDeviceCount: 1, llDevicePresent: true, deviceEnabled: true })
    const { page, app } = render(snapshot)
    expect(page.text()).toContain('检测到之前启用的设备')
    const button = page.get('button.secondary')
    expect(button.text()).toBe('切回实体屏')
    app.snapshot.sunshine.running = true
    await flushPromises()
    expect(button.attributes('disabled')).toBeDefined()
    app.snapshot.sunshine.running = false
    await flushPromises()
    const restored = structuredClone(snapshot)
    restored.virtualDisplay!.deviceEnabled = false
    vi.mocked(bridge.restoreRetainedDisplay).mockResolvedValueOnce(restored)
    await button.trigger('click')
    await flushPromises()
    expect(bridge.restoreRetainedDisplay).toHaveBeenCalledTimes(1)
    expect(bridge.setVirtualDisplay).not.toHaveBeenCalled()
    expect(page.text()).toContain('LL 管理 1 个虚拟显示设备，当前已停用')
    expect(page.text()).not.toContain('切回实体屏')
    expect(app.snapshot.preferences.virtualDisplay).toBe(false)
  })

  it('不将缺少安装记录的 LL 实例误报为其他软件，多个兼容设备也不接管', async () => {
    const snapshot = fixture()
    Object.assign(snapshot.virtualDisplay!, { compatibleDeviceCount: 1, llDevicePresent: true, driverManaged: false })
    const { page, app } = render(snapshot)
    expect(page.text()).toContain('无法核对安装记录')
    expect(page.text()).not.toContain('其他软件')
    const toggle = page.get('[role="switch"][aria-label="虚拟显示器"]')
    expect(toggle.attributes('disabled')).toBeDefined()
    Object.assign(app.snapshot.virtualDisplay!, { compatibleDeviceCount: 2, driverManaged: true, deviceEnabled: true })
    await flushPromises()
    expect(page.text()).toContain('2 个兼容虚拟显示设备。其中 1 个由 LL 管理')
    expect(toggle.attributes('disabled')).toBeDefined()
    expect(page.text()).not.toContain('切回实体屏')
  })

  it('只有当前接受控制启用了编码兼容处理才提示 CPU 成本', async () => {
    const snapshot = fixture()
    snapshot.preferences.virtualDisplay = true
    snapshot.sunshine.running = true
    const { app, page } = render(snapshot)
    expect(page.text()).not.toContain('H.264 软件编码')
    app.snapshot.sunshine.compatibilityEncoder = true
    await flushPromises()
    expect(page.text()).toContain('H.264 软件编码')
    expect(page.text()).toContain('CPU 占用')
    app.snapshot.sunshine.running = false
    await flushPromises()
    expect(page.text()).not.toContain('H.264 软件编码')
  })

  it('打开设置保持默认关闭，未安装时仍可通过开关开启，无独立安装或恢复入口', async () => {
    const snapshot = fixture(false)
    delete snapshot.virtualDisplay
    const { page } = render(snapshot)
    await flushPromises()
    const toggle = page.get('[role="switch"][aria-label="虚拟显示器"]')
    expect(toggle.attributes('aria-checked')).toBe('false')
    expect(toggle.attributes('disabled')).toBeUndefined()
    expect(bridge.setVirtualDisplay).not.toHaveBeenCalled()
    expect(page.text()).toContain('首次开启会自动准备内置驱动')
    expect(page.text()).toContain('关闭或开启实体显示器，须先在被控电脑开启此项')
    const actions = page.findAll('button').map(button => button.text())
    for (const label of ['安装驱动', '移除驱动', '恢复原屏幕']) expect(actions).not.toContain(label)
  })

  it('首次开启只调用集成命令，等待成功确认，重复点击不提交第二次', async () => {
    const snapshot = fixture(false)
    const { app, page } = render(snapshot)
    let finish!: (value: AppSnapshot) => void
    vi.mocked(bridge.setVirtualDisplay).mockImplementationOnce(() => new Promise(resolve => { finish = resolve }))
    const toggle = page.get('[role="switch"][aria-label="虚拟显示器"]')
    await toggle.trigger('click')
    await flushPromises()
    expect(toggle.attributes('aria-checked')).toBe('false')
    expect(toggle.attributes('disabled')).toBeDefined()
    expect(page.get('[aria-label="虚拟显示器状态"]').text()).toContain('正在准备')
    await toggle.trigger('click')
    expect(bridge.setVirtualDisplay).toHaveBeenCalledTimes(1)
    expect(bridge.setVirtualDisplay).toHaveBeenCalledWith({ enabled: true, width: 1920, height: 1080, refreshRate: 60 })
    const confirmed = structuredClone(snapshot)
    confirmed.preferences.virtualDisplay = true
    confirmed.virtualDisplay!.driverInstalled = true
    confirmed.virtualDisplay!.driverManaged = true
    finish(confirmed)
    await flushPromises()
    expect(app.snapshot.preferences.virtualDisplay).toBe(true)
    expect(toggle.attributes('aria-checked')).toBe('true')
  })

  it('开启失败保持关闭并显示稳定错误，不出现安装或手动恢复流程', async () => {
    const { app, page } = render(fixture(false))
    vi.mocked(bridge.setVirtualDisplay).mockRejectedValueOnce({ code: 'SYSTEM_FAILED', message: '虚拟显示器暂时无法开启。' })
    await page.get('[role="switch"][aria-label="虚拟显示器"]').trigger('click')
    await flushPromises()
    expect(app.snapshot.preferences.virtualDisplay).toBe(false)
    expect(page.get('[role="switch"][aria-label="虚拟显示器"]').attributes('aria-checked')).toBe('false')
    expect(page.text()).toContain('虚拟显示器暂时无法开启')
    expect(page.text()).not.toContain('恢复原屏幕')
    expect(page.text()).not.toContain('安装驱动')
  })

  it('自动画质没有独立配置，活动时显示实际模式及兼容说明', async () => {
    const snapshot = fixture()
    snapshot.virtualDisplay!.active = true
    Object.assign(snapshot.virtualDisplay!, { width: 2560, height: 1440, refreshRate: 59.94, scalePercent: 150, status: '自动沿用实体屏配置' })
    const { app, page } = render(snapshot)
    expect(page.findAll('select')).toHaveLength(0)
    expect(page.get('[aria-label="虚拟屏自动画质"]').text()).toContain('2560 × 1440 · 59.94 Hz')
    expect(page.get('[aria-label="虚拟屏显示缩放"]').text()).toBe('150%')
    expect(page.text()).toContain('自动沿用实体屏配置')
    app.snapshot.virtualDisplay!.status = '实体屏刷新率较高，已使用兼容刷新率'
    await flushPromises()
    expect(page.text()).toContain('已使用兼容刷新率')
  })

  it('停止接受控制后，即使保留待清理直连记录也能关闭开关', async () => {
    const snapshot = fixture()
    snapshot.preferences.virtualDisplay = true
    snapshot.virtualDisplay!.active = true
    snapshot.virtualDisplay!.recoveryPending = true
    snapshot.directAcceptance = { access: 'lan', address: '192.0.2.1', port: 47989 }
    snapshot.sunshine.running = false
    const { page } = render(snapshot)
    const toggle = page.get('[role="switch"][aria-label="虚拟显示器"]')
    expect(toggle.attributes('disabled')).toBeUndefined()
    const disabled = structuredClone(snapshot)
    disabled.preferences.virtualDisplay = false
    disabled.virtualDisplay!.active = false
    disabled.virtualDisplay!.recoveryPending = false
    disabled.directAcceptance = null
    vi.mocked(bridge.setVirtualDisplay).mockResolvedValueOnce(disabled)
    await toggle.trigger('click')
    await flushPromises()
    expect(bridge.setVirtualDisplay).toHaveBeenCalledWith({ enabled: false, width: 1920, height: 1080, refreshRate: 60 })
    expect(toggle.attributes('aria-checked')).toBe('false')
  })

  it('沿用旧 Data 自动接受控制时可以直接关闭再开启，保留接受控制和其他软件的设备', async () => {
    const snapshot = fixture()
    snapshot.preferences.acceptControl = true
    snapshot.preferences.virtualDisplay = true
    snapshot.sunshine.running = true
    snapshot.virtualDisplay!.recoveryPending = true
    snapshot.virtualDisplay!.error = '旧记录不一致'
    const { app, page } = render(snapshot)
    const toggle = page.get('[role="switch"][aria-label="虚拟显示器"]')
    for (const enabled of [false, true]) {
      expect(toggle.attributes('disabled')).toBeUndefined()
      const confirmed = structuredClone(snapshot)
      confirmed.preferences.virtualDisplay = enabled
      confirmed.virtualDisplay!.recoveryPending = false
      confirmed.virtualDisplay!.error = null
      vi.mocked(bridge.setVirtualDisplay).mockResolvedValueOnce(confirmed)
      await toggle.trigger('click')
      await flushPromises()
      expect(bridge.setVirtualDisplay).toHaveBeenLastCalledWith(expect.objectContaining({ enabled }))
      expect(toggle.attributes('aria-checked')).toBe(String(enabled))
      expect(app.snapshot.preferences.acceptControl && app.snapshot.sunshine.running).toBe(true)
      expect(page.text()).not.toContain('旧记录不一致')
    }
    const external = fixture()
    external.virtualDisplay!.driverManaged = false
    app.apply(external)
    await flushPromises()
    expect(page.get('[role="switch"][aria-label="虚拟显示器"]').attributes('disabled')).toBeDefined()
    expect(page.text()).toContain('其他软件的虚拟显示组件')
  })

  it('网页预览保持不可操作，不调用集成命令', async () => {
    environment.native = false
    const { page } = render(fixture(false))
    expect(page.get('[role="switch"][aria-label="虚拟显示器"]').attributes('disabled')).toBeDefined()
    await page.get('[role="switch"][aria-label="虚拟显示器"]').trigger('click')
    expect(bridge.setVirtualDisplay).not.toHaveBeenCalled()
    expect(page.text()).toContain('Windows 桌面程序')
  })
})
