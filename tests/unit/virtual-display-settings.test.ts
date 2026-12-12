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
  bridge: { setVirtualDisplay: vi.fn() },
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
  it('打开设置保持默认关闭，未安装时仍可通过开关开启，无独立安装或恢复入口', async () => {
    const snapshot = fixture(false)
    delete snapshot.virtualDisplay
    const { page } = render(snapshot)
    await flushPromises()
    const toggle = page.get('[role="switch"][aria-label="虚拟显示器"]')
    expect(toggle.attributes('aria-checked')).toBe('false')
    expect(toggle.attributes('disabled')).toBeUndefined()
    expect(bridge.setVirtualDisplay).not.toHaveBeenCalled()
    expect(page.text()).toContain('首次开启自动准备')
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

  it('画质草稿只在应用后提交，关闭时也可保存下次使用的画质', async () => {
    const snapshot = fixture()
    const { page } = render(snapshot)
    await page.get('[aria-label="虚拟屏分辨率"]').setValue('2560x1440')
    await page.get('[aria-label="虚拟屏刷新率"]').setValue('30')
    expect(bridge.setVirtualDisplay).not.toHaveBeenCalled()
    const confirmed = structuredClone(snapshot)
    Object.assign(confirmed.preferences, { virtualDisplayWidth: 2560, virtualDisplayHeight: 1440, virtualDisplayRefreshRate: 30 })
    vi.mocked(bridge.setVirtualDisplay).mockResolvedValueOnce(confirmed)
    await page.findAll('button').find(button => button.text() === '应用设置')!.trigger('click')
    await flushPromises()
    expect(bridge.setVirtualDisplay).toHaveBeenCalledWith({ enabled: false, width: 2560, height: 1440, refreshRate: 30 })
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
    expect(page.get('[aria-label="虚拟屏分辨率"]').attributes('disabled')).toBeDefined()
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

  it('正在接受控制时锁定设置，其他软件的虚拟显示组件不被接管', async () => {
    const snapshot = fixture()
    snapshot.preferences.acceptControl = true
    snapshot.sunshine.running = true
    const { app, page } = render(snapshot)
    expect(page.get('[role="switch"][aria-label="虚拟显示器"]').attributes('disabled')).toBeDefined()
    expect(page.get('[aria-label="虚拟屏分辨率"]').attributes('disabled')).toBeDefined()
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
    expect(page.get('[aria-label="虚拟屏分辨率"]').attributes('disabled')).toBeDefined()
    await page.get('[role="switch"][aria-label="虚拟显示器"]').trigger('click')
    expect(bridge.setVirtualDisplay).not.toHaveBeenCalled()
    expect(page.text()).toContain('Windows 桌面程序')
  })
})
