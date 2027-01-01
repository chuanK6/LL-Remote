import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { invoke } from '@tauri-apps/api/core'
import { flushPromises, mount, type VueWrapper } from '@vue/test-utils'
import { bridge } from '../../src/bridge'
import { defaultShortcuts } from '../../src/shortcuts'
import { defaultStream, emptySession, type SessionSnapshot } from '../../src/types'
import SessionPanel from '../../src/pages/SessionPanel.vue'
import SessionAnnotationToolbar from '../../src/pages/SessionAnnotationToolbar.vue'

vi.mock('../../src/bridge', () => ({
  native: true,
  bridge: {
    sessionControlsState: vi.fn().mockResolvedValue({ shortcuts: {}, performanceEnabled: false, panel: null }),
    session: vi.fn(), updateSession: vi.fn(), setAnnotationToolbar: vi.fn(), disconnect: vi.fn(),
    listenSession: vi.fn().mockResolvedValue(() => {}),
  },
}))
vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn().mockResolvedValue(false) }))
vi.mock('@tauri-apps/api/event', () => ({ listen: vi.fn().mockResolvedValue(() => {}) }))
vi.mock('@tauri-apps/api/window', () => ({ getCurrentWindow: () => ({ onFocusChanged: vi.fn().mockResolvedValue(() => {}) }) }))

let panel: VueWrapper | undefined
beforeEach(() => { vi.mocked(invoke).mockResolvedValue(false) })
afterEach(() => { panel?.unmount(); panel = undefined; vi.clearAllMocks(); document.documentElement.classList.remove('session-window') })

async function openPanel(overrides: Partial<SessionSnapshot> = {}) {
  const session = { ...emptySession(), id: 'active-session', stage: 'streaming', preferences: defaultStream(), ...overrides }
  vi.mocked(bridge.session).mockResolvedValue(session)
  panel = mount(SessionPanel)
  await flushPromises()
  await panel.get('.session-ball').trigger('click')
  await flushPromises()
  return session
}

async function openPage(page: string) {
  await panel!.get(`[data-page="${page}"]`).trigger('click')
  await flushPromises()
}

async function backToMenu() {
  await panel!.get('[aria-label="返回菜单"]').trigger('click')
  await flushPromises()
}

async function openToolbar(overrides: Partial<SessionSnapshot['annotation']> = {}) {
  const session = {
    ...emptySession(), id: 'active-session', stage: 'streaming', viewing: true,
    annotation: { ...emptySession().annotation, toolbarOpen: true, ...overrides },
  }
  vi.mocked(bridge.session).mockResolvedValue(session)
  panel = mount(SessionAnnotationToolbar)
  await flushPromises()
  return session
}

describe('观看画笔工具栏', () => {
  it('观看模式从悬浮球打开独立工具栏', async () => {
    const session = await openPanel()
    await openPage('tools')
    const annotation = panel!.get('.annotation-entry')
    expect(annotation.attributes('disabled')).toBeDefined()
    vi.mocked(bridge.updateSession).mockResolvedValueOnce({ ...session, viewing: true })
    await panel!.get('[role="switch"][aria-label="观看模式"]').trigger('click')
    await flushPromises()
    expect(panel!.find('[aria-label="观看工具"]').exists()).toBe(false)
    expect(annotation.attributes('disabled')).toBeUndefined()
    vi.mocked(bridge.setAnnotationToolbar).mockResolvedValueOnce({
      ...session, viewing: true, annotation: { ...session.annotation, toolbarOpen: true },
    })
    await panel!.get('.annotation-entry').trigger('click')
    await flushPromises()
    expect(bridge.setAnnotationToolbar).toHaveBeenCalledWith('active-session', true)
    expect(panel!.find('.session-ball').exists()).toBe(true)
  })
  it('标注未认证时允许拖拽和缩放，并提供重连', async () => {
    const session = await openToolbar({ message: '标注配对证书握手超时' })
    const tools = panel!.get('[aria-label="观看工具"]').findAll('button')
    expect(tools[0]!.attributes('disabled')).toBeDefined()
    expect(tools[1]!.attributes('disabled')).toBeUndefined()
    expect(panel!.get('[aria-label="放大画面"]').attributes('disabled')).toBeUndefined()
    expect(panel!.get('.retry-button').attributes('title')).toContain('握手超时')
    expect(panel!.find('.toolbar-status').exists()).toBe(false)
    vi.mocked(bridge.updateSession).mockResolvedValueOnce({
      ...session, annotation: { ...session.annotation, available: true, renderMode: 'captured', message: null },
    })
    await panel!.get('.retry-button').trigger('click')
    await flushPromises()
    expect(bridge.updateSession).toHaveBeenCalledWith('active-session', { kind: 'annotation', action: 'retry' })
    expect(panel!.find('.retry-button').exists()).toBe(false)
    expect(tools[0]!.attributes('disabled')).toBeUndefined()
  })
  it('从工具栏选择画笔、缩放、Esc 清屏并关闭', async () => {
    const session = await openToolbar({ available: true, strokes: 1 })
    expect(panel!.get('[aria-label="撤销"]').attributes('title')).toContain('右键')
    expect(panel!.get('[aria-label="清空标注"]').attributes('title')).toContain('Esc')
    expect(panel!.get('[aria-label="关闭画笔工具"]').text()).toBe('')
    let acknowledge!: (value: typeof session) => void
    vi.mocked(bridge.updateSession).mockImplementationOnce(() => new Promise(resolve => { acknowledge = resolve }))
    const pen = panel!.get('[aria-label="观看工具"]').findAll('button')[0]!
    await pen.trigger('click')
    expect(pen.attributes('disabled')).toBeDefined()
    expect(bridge.updateSession).toHaveBeenCalledWith('active-session', { kind: 'annotation', action: 'pen' })
    acknowledge({ ...session, annotation: { ...session.annotation, tool: 'pen' } })
    await flushPromises()
    expect(pen.attributes('aria-pressed')).toBe('true')
    const zoomed = { ...session, annotation: { ...session.annotation, zoom: 1.25 } }
    vi.mocked(bridge.updateSession).mockResolvedValueOnce(zoomed)
    await panel!.get('[aria-label="放大画面"]').trigger('click')
    await flushPromises()
    expect(panel!.get('[aria-label="画面缩放"]').text()).toContain('125%')
    vi.mocked(bridge.updateSession).mockResolvedValueOnce({
      ...zoomed, annotation: { ...zoomed.annotation, strokes: 0 },
    })
    window.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', cancelable: true }))
    await flushPromises()
    expect(bridge.updateSession).toHaveBeenLastCalledWith('active-session', { kind: 'annotation', action: 'clear' })
    expect(panel!.get('[aria-label="清空标注"]').attributes('disabled')).toBeDefined()
    vi.mocked(bridge.setAnnotationToolbar).mockResolvedValueOnce({
      ...zoomed, annotation: { ...zoomed.annotation, toolbarOpen: false },
    })
    await panel!.get('[aria-label="关闭画笔工具"]').trigger('click')
    await flushPromises()
    expect(bridge.setAnnotationToolbar).toHaveBeenCalledWith('active-session', false)
  })
})

describe('悬浮球操作模式', () => {
  it('同一会话可从正常切到观看再切回，只有确认后更新选中状态', async () => {
    const session = await openPanel()
    await openPage('tools')
    let acknowledge!: (value: typeof session) => void
    vi.mocked(bridge.updateSession).mockImplementationOnce(() => new Promise(resolve => { acknowledge = resolve }))
    const viewing = () => panel!.get('[role="switch"][aria-label="观看模式"]')
    await viewing().trigger('click')
    expect(bridge.updateSession).toHaveBeenCalledWith('active-session', { kind: 'viewing', enabled: true })
    expect(viewing().attributes('aria-checked')).toBe('false')
    expect(viewing().attributes('disabled')).toBeDefined()
    acknowledge({ ...session, viewing: true })
    await flushPromises()
    expect(viewing().attributes('aria-checked')).toBe('true')
    await backToMenu()
    await openPage('peripherals')
    expect(panel!.get('[aria-label="鼠标模式"]').findAll('button').every(button => button.attributes('disabled') !== undefined)).toBe(true)
    await backToMenu()
    await openPage('tools')
    vi.mocked(bridge.updateSession).mockResolvedValueOnce(session)
    await viewing().trigger('click')
    await flushPromises()
    expect(bridge.updateSession).toHaveBeenLastCalledWith('active-session', { kind: 'viewing', enabled: false })
    expect(viewing().attributes('aria-checked')).toBe('false')
    expect(panel!.get('.annotation-entry').attributes('disabled')).toBeDefined()
  })

  it('内核拒绝切换时保持原模式并显示错误', async () => {
    await openPanel()
    await openPage('tools')
    vi.mocked(bridge.updateSession).mockRejectedValueOnce({ code: 'PROTOCOL_UNSUPPORTED', message: '观看模式未确认' })
    const viewing = panel!.get('[role="switch"][aria-label="观看模式"]')
    await viewing.trigger('click')
    await flushPromises()
    expect(viewing.attributes('aria-checked')).toBe('false')
    expect(panel!.text()).toContain('观看模式未确认')
  })
})

describe('悬浮球设置菜单', () => {
  it('实体屏已开启时，按本次开屏编号重连，传输和标注期间保留串流', async () => {
    const returned = { available: true, pending: false, virtualPrivacy: true, virtualActive: false,
      physicalPending: false, mode: 'disabled', wallpaper: 1, error: '请暂停键鼠操作。', videoState: 'stalled', wakeId: 21 } as const
    const session = await openPanel({ privacyScreen: returned })
    await openPage('security')
    const page = panel!.get('.privacy-page')
    expect(page.text()).toContain('已切回实体屏')
    expect(page.text()).toContain('退出本次远控并重新连接')
    expect(page.text()).toContain('画面未更新')
    expect(page.find('.privacy-refresh').exists()).toBe(false)
    const receive = vi.mocked(bridge.listenSession).mock.calls[0]![0]
    receive({ ...session, sharing: { available: true, open: true, error: '' } })
    await flushPromises()
    expect(page.get('.privacy-reconnect').attributes('disabled')).toBeDefined()
    expect(page.text()).toContain('完成传输')
    receive({ ...session, annotation: { ...session.annotation, strokes: 1 } })
    await flushPromises()
    expect(page.get('.privacy-reconnect').attributes('disabled')).toBeDefined()
    expect(page.text()).toContain('清空标注')
    receive({ ...session, privacyScreen: { ...returned, wakeId: 22, videoState: 'resetting' } })
    await flushPromises()
    expect(page.text()).toContain('正在恢复画面')
    vi.mocked(bridge.updateSession).mockResolvedValueOnce({ ...session, stage: 'reconnecting', privacyScreen: undefined })
    await page.get('.privacy-reconnect').trigger('click')
    await flushPromises()
    expect(bridge.updateSession).toHaveBeenLastCalledWith('active-session', { kind: 'reconnectVideo', wakeId: 22 })
    expect(page.text()).toContain('正在重连画面')
    expect(page.find('.privacy-reconnect').exists()).toBe(false)
    receive({ ...session, privacyScreen: { ...returned, virtualActive: true, physicalPending: true } })
    await flushPromises()
    expect(page.find('.privacy-reconnect').exists()).toBe(false)
    expect(page.get('.privacy-wake').text()).toContain('重试开启显示器')
  })

  it('关屏等待虚拟输出确认，恢复失败可单独重试点亮，保留已解除的输入保护状态', async () => {
    const ready = { available: true, pending: false, mode: 'disabled', wallpaper: 1, error: null, virtualPrivacy: true } as const
    const session = await openPanel({ privacyScreen: ready })
    await openPage('security')
    const settings = panel!.get('.privacy-page')
    await settings.findAll('.privacy-modes button')[1]!.trigger('click')
    expect(settings.text()).toContain('失去视频信号')
    expect(settings.text()).not.toContain('DDC/CI')
    vi.mocked(bridge.updateSession).mockResolvedValueOnce({ ...session, privacyScreen: { ...ready, pending: true } })
    await settings.get('.privacy-virtual .primary').trigger('click')
    await flushPromises()
    expect(bridge.updateSession).toHaveBeenLastCalledWith('active-session', { kind: 'privacyScreen', mode: 'off', wallpaper: 1 })
    expect(settings.get('.privacy-status').text()).toBe('正在切换…')
    expect(settings.get('[role=switch]').attributes('aria-checked')).toBe('false')
    expect(settings.get('.privacy-virtual .primary').attributes('disabled')).toBeDefined()
    const receive = vi.mocked(bridge.listenSession).mock.calls[0]![0]
    receive({ ...session, privacyScreen: { ...ready, mode: 'off', virtualActive: true } })
    await flushPromises()
    expect(settings.get('.privacy-status').text()).toBe('仅虚拟屏')
    expect(settings.get('[role=switch]').attributes('aria-checked')).toBe('true')
    expect(settings.get('.privacy-modes button').attributes('disabled')).toBeDefined()
    vi.mocked(bridge.updateSession).mockResolvedValueOnce({
      ...session, privacyScreen: { ...ready, virtualActive: true, physicalPending: true, error: '实体屏尚未确认可用' },
    })
    await settings.get('.privacy-wake').trigger('click')
    await flushPromises()
    expect(bridge.updateSession).toHaveBeenLastCalledWith('active-session', { kind: 'privacyScreen', mode: 'wake', wallpaper: 1 })
    expect(settings.get('[role=switch]').attributes('aria-checked')).toBe('false')
    expect(settings.text()).toContain('当前使用虚拟屏')
    expect(settings.get('.privacy-wake').text()).toBe('重试开启显示器')
    vi.mocked(bridge.updateSession).mockResolvedValueOnce(session)
    await settings.get('.privacy-wake').trigger('click')
    await flushPromises()
    expect(settings.find('.privacy-wake').exists()).toBe(false)
    expect(settings.find('.privacy-message').exists()).toBe(false)
  })
  it('已自动切到虚拟屏也能唤醒，关闭隐私开关仍走原解除命令', async () => {
    const ready = { available: true, pending: false, mode: 'disabled', wallpaper: 2, error: null,
      virtualPrivacy: true, virtualActive: true } as const
    const session = await openPanel({ privacyScreen: ready })
    await openPage('security')
    expect(panel!.get('.privacy-wake').text()).toBe('开启显示器')
    const receive = vi.mocked(bridge.listenSession).mock.calls[0]![0]
    receive({ ...session, privacyScreen: { ...ready, mode: 'off' } })
    await flushPromises()
    vi.mocked(bridge.updateSession).mockResolvedValueOnce(session)
    await panel!.get('[role=switch]').trigger('click')
    await flushPromises()
    expect(bridge.updateSession).toHaveBeenLastCalledWith('active-session', { kind: 'privacyScreen', mode: 'disabled', wallpaper: 2 })
  })
  it('仅虚拟屏时可刷新画面，重试期间不改变关屏和键鼠保护状态', async () => {
    const off = { available: true, pending: false, mode: 'off', wallpaper: 1, error: null,
      virtualPrivacy: true, virtualActive: true, refreshAvailable: true, videoState: 'stalled' } as const
    const session = await openPanel({ privacyScreen: off })
    await openPage('security')
    const settings = panel!.get('.privacy-page')
    expect(settings.get('.privacy-status').text()).toBe('画面未更新')
    vi.mocked(bridge.updateSession).mockResolvedValueOnce({
      ...session, privacyScreen: { ...off, pending: true, videoState: 'refreshing' },
    })
    await settings.get('.privacy-refresh').trigger('click')
    await flushPromises()
    expect(bridge.updateSession).toHaveBeenLastCalledWith('active-session', { kind: 'privacyScreen', mode: 'refresh', wallpaper: 1 })
    expect(settings.get('.privacy-status').text()).toBe('正在刷新…')
    expect(settings.get('.privacy-refresh').attributes('disabled')).toBeDefined()
    expect(settings.get('[role=switch]').attributes('aria-checked')).toBe('true')
    const receive = vi.mocked(bridge.listenSession).mock.calls[0]![0]
    receive({ ...session, privacyScreen: { ...off, videoState: 'checking' } })
    await flushPromises()
    expect(settings.get('.privacy-status').text()).toBe('正在确认画面…')
    expect(settings.get('.privacy-wake').attributes('disabled')).toBeUndefined()
    receive({ ...session, privacyScreen: { ...off, refreshAvailable: false, videoState: 'rendering' } })
    await flushPromises()
    expect(settings.find('.privacy-refresh').exists()).toBe(false)
    expect(settings.get('.privacy-status').text()).toBe('仅虚拟屏')
  })
  it('旧版或未启用虚拟屏时说明开关前提，仍保留 DDC/CI 待机', async () => {
    await openPanel({ privacyScreen: { available: true, pending: false, mode: 'disabled', wallpaper: 1, error: null } })
    await openPage('security')
    await panel!.findAll('.privacy-modes button')[1]!.trigger('click')
    expect(panel!.text()).toContain('DDC/CI')
    expect(panel!.text()).toContain('开关显示器需先启用虚拟屏')
    expect(panel!.text()).toContain('前往「设置 → 电源与屏幕」开启「虚拟显示器」')
    expect(panel!.find('.privacy-refresh').exists()).toBe(false)
    expect(panel!.find('.privacy-wake').exists()).toBe(false)
    expect(bridge.updateSession).not.toHaveBeenCalled()
  })
  it('安全菜单按被控端确认的状态显示隐私屏，并提交壁纸选择', async () => {
    const ready = { available: true, pending: false, mode: 'disabled', wallpaper: 1, error: null } as const
    const session = await openPanel()
    vi.mocked(bridge.updateSession).mockResolvedValueOnce({ ...session, privacyScreen: ready })
    await openPage('security')
    expect(bridge.updateSession).toHaveBeenLastCalledWith('active-session', {
      kind: 'privacyScreen', mode: 'query', wallpaper: 1,
    })
    const settings = panel!.get('[aria-label="隐私屏设置"]')
    expect(settings.findAll('.wallpaper-choice')).toHaveLength(13)
    await settings.get('[aria-label="壁纸 3"]').trigger('click')
    expect(settings.get('img').attributes('src')).toContain('/3.jpg')
    expect(bridge.updateSession).toHaveBeenCalledTimes(1)
    vi.mocked(bridge.updateSession).mockResolvedValueOnce({
      ...session, privacyScreen: { ...ready, mode: 'wallpaper', wallpaper: 3 },
    })
    await settings.get('[role="switch"]').trigger('click')
    await flushPromises()
    expect(bridge.updateSession).toHaveBeenLastCalledWith('active-session', {
      kind: 'privacyScreen', mode: 'wallpaper', wallpaper: 3,
    })
    expect(settings.get('[role="status"]').text()).toBe('壁纸保护中')
    expect(settings.get('[role="switch"]').attributes('aria-checked')).toBe('true')
    await settings.get('[aria-label="下一张壁纸"]').trigger('click')
    expect(settings.get('.privacy-apply').text()).toBe('应用更改')
    vi.mocked(bridge.updateSession).mockResolvedValueOnce({
      ...session, privacyScreen: { ...ready, mode: 'wallpaper', wallpaper: 4 },
    })
    await settings.get('.privacy-apply').trigger('click')
    await flushPromises()
    expect(settings.find('.privacy-apply').exists()).toBe(false)
    expect(bridge.updateSession).toHaveBeenLastCalledWith('active-session', {
      kind: 'privacyScreen', mode: 'wallpaper', wallpaper: 4,
    })
  })
  it('观看模式不能开启共享', async () => {
    await openPanel({ viewing: true, sharing: { available: true, open: false, error: '' } })
    await openPage('sharing')
    expect(panel!.get('.panel-body').text()).toContain('关闭观看模式')
    expect(panel!.find('.menu-list').exists()).toBe(true)
    expect(bridge.updateSession).not.toHaveBeenCalled()
  })
  it('文件传输从菜单直接打开并收起面板', async () => {
    const session = await openPanel({ sharing: { available: true, open: false, error: '' } })
    vi.mocked(bridge.updateSession).mockResolvedValueOnce(session)
    await openPage('sharing')
    expect(bridge.updateSession).toHaveBeenLastCalledWith('active-session', { kind: 'sharing', open: true })
    expect(panel!.find('.menu-list').exists()).toBe(false)
  })
  it('禁用传输时留在菜单并提示', async () => {
    await openPanel({ sharing: { available: false, open: false, error: '被控端已关闭文件传输' } })
    await openPage('sharing')
    expect(panel!.text()).toContain('被控端已关闭文件传输')
    expect(bridge.updateSession).not.toHaveBeenCalled()
  })
  it.each([
    ['resolution', 'quality-resolution'],
    ['frameRate', 'quality-fps'],
    ['bitrate', 'quality-bitrate'],
    ['windowAspect', 'sessionWindowAspect'],
  ] as const)('快捷键首次唤起悬浮球时直接定位 %s', async (action, control) => {
    vi.mocked(bridge.session).mockResolvedValue({
      ...emptySession(), id: 'active-session', stage: 'streaming', preferences: defaultStream(),
    })
    vi.mocked(bridge.sessionControlsState).mockResolvedValueOnce({
      shortcuts: defaultShortcuts(), performanceEnabled: false, panel: action,
    })
    panel = mount(SessionPanel, { attachTo: document.body })
    await flushPromises()
    expect(bridge.sessionControlsState).toHaveBeenCalledExactlyOnceWith('active-session')
    expect(document.activeElement?.id).toBe(control)
    expect(bridge.updateSession).not.toHaveBeenCalled()
  })

  it('按顺序显示十项，更多展示当前会话的真实设置，最后一项退出当前会话', async () => {
    const session = await openPanel()
    const labels = panel!.get('.menu-list').findAll('.menu-row').map(button => button.text())
    expect(labels).toEqual(['分辨率、帧率、码率', '调整窗口', '声音', '外设', '工具', '文件传输', '安全', '更多', '全屏', '退出远控'])
    await openPage('more')
    expect(panel!.get('.session-details').text()).toContain('1920 × 1080 · 60 FPS')
    expect(panel!.get('.session-details').text()).toContain('15 Mbps')
    expect(bridge.updateSession).not.toHaveBeenCalled()
    await backToMenu()
    vi.mocked(bridge.disconnect).mockResolvedValueOnce({ ...session, stage: 'disconnected' })
    await panel!.get('.exit-row').trigger('click')
    expect(bridge.disconnect).toHaveBeenCalledWith('active-session')
  })

  it('三项画质先留在草稿，应用时只发一次完整请求', async () => {
    const session = await openPanel()
    await openPage('quality')
    const apply = panel!.get('.apply-quality')
    expect(apply.attributes('disabled')).toBeDefined()
    await panel!.get('#quality-resolution').setValue('2560x1440')
    await panel!.get('#quality-fps').setValue('120')
    await panel!.get('.bitrate-number').setValue('32')
    await panel!.get('.bitrate-number').trigger('blur')
    expect(bridge.updateSession).not.toHaveBeenCalled()
    let acknowledge!: (value: typeof session) => void
    vi.mocked(bridge.updateSession).mockImplementationOnce(() => new Promise(resolve => { acknowledge = resolve }))
    await apply.trigger('click')
    expect(bridge.updateSession).toHaveBeenCalledExactlyOnceWith('active-session', {
      kind: 'quality', width: 2560, height: 1440, fps: 120, bitrateKbps: 32000,
    })
    expect(apply.attributes('disabled')).toBeDefined()
    acknowledge({ ...session, preferences: { ...defaultStream(), width: 2560, height: 1440, fps: 120, bitrateKbps: 32000 } })
    await flushPromises()
    expect(apply.attributes('disabled')).toBeDefined()
  })

  it('返回菜单会放弃未应用的画质草稿', async () => {
    await openPanel()
    await openPage('quality')
    await panel!.get('#quality-fps').setValue('120')
    await backToMenu()
    await openPage('quality')
    expect((panel!.get('#quality-fps').element as HTMLSelectElement).value).toBe('60')
    expect(bridge.updateSession).not.toHaveBeenCalled()
  })

  it('全屏从主菜单一键切换，失败不收起，退出时恢复无边框', async () => {
    const session = await openPanel({ preferences: { ...defaultStream(), windowMode: 'borderless' } })
    vi.mocked(bridge.updateSession).mockRejectedValueOnce(new Error())
    await panel!.get('.fullscreen-row').trigger('click')
    await flushPromises()
    expect(bridge.updateSession).toHaveBeenCalledWith('active-session', { kind: 'window', mode: 'fullscreen' })
    expect(panel!.get('.fullscreen-row').text()).toBe('全屏')
    vi.mocked(bridge.updateSession).mockResolvedValueOnce({
      ...session, restoreWindowMode: 'borderless', preferences: { ...defaultStream(), windowMode: 'fullscreen' },
    })
    await panel!.get('.fullscreen-row').trigger('click')
    await flushPromises()
    await panel!.get('.session-ball').trigger('click')
    await flushPromises()
    expect(panel!.get('.fullscreen-row').text()).toBe('退出全屏')
    vi.mocked(bridge.updateSession).mockResolvedValueOnce(session)
    await panel!.get('.fullscreen-row').trigger('click')
    await flushPromises()
    expect(bridge.updateSession).toHaveBeenLastCalledWith('active-session', { kind: 'window', mode: 'borderless' })
  })

  it('窗口比例独立应用，切到无边框后暂时禁用比例预设', async () => {
    const session = await openPanel()
    await openPage('window')
    expect(panel!.get('[aria-label="窗口模式"]').text()).not.toContain('全屏')
    const preferences = { ...defaultStream(), windowAspect: '4:3' } as const
    vi.mocked(bridge.updateSession).mockResolvedValueOnce({ ...session, preferences })
    await panel!.get('#sessionWindowAspect').setValue('4:3')
    await flushPromises()
    expect(bridge.updateSession).toHaveBeenLastCalledWith('active-session', { kind: 'windowAspect', aspect: '4:3' })
    vi.mocked(bridge.updateSession).mockResolvedValueOnce({ ...session, preferences: { ...preferences, windowMode: 'borderless' } })
    await panel!.get('[aria-label="窗口模式"]').findAll('button').find(button => button.text() === '无边框')!.trigger('click')
    await flushPromises()
    expect(bridge.updateSession).toHaveBeenLastCalledWith('active-session', { kind: 'window', mode: 'borderless' })
    expect(panel!.get('#sessionWindowAspect').attributes('disabled')).toBeDefined()
  })

  it('声音、外设和性能监测使用各自的会话设置', async () => {
    const session = await openPanel()
    await openPage('sound')
    vi.mocked(bridge.updateSession).mockResolvedValueOnce({ ...session, preferences: { ...defaultStream(), volume: 40 } })
    await panel!.get('#sessionVolume').setValue('40')
    await flushPromises()
    expect(bridge.updateSession).toHaveBeenLastCalledWith('active-session', {
      kind: 'audio', volume: 40, muted: false, device: '', hostAudio: false,
    })
    vi.mocked(bridge.updateSession).mockResolvedValueOnce({ ...session, preferences: { ...defaultStream(), volume: 40, muted: true } })
    await panel!.get('[role="switch"][aria-label="本机静音"]').trigger('click')
    await flushPromises()
    expect(panel!.get('[role="switch"][aria-label="本机静音"]').attributes('aria-checked')).toBe('true')
    const host = panel!.get('[role="switch"][aria-label="被控端静音运行"]')
    expect(host.attributes('aria-checked')).toBe('true')
    vi.mocked(bridge.updateSession).mockResolvedValueOnce({ ...session, preferences: { ...defaultStream(), volume: 40, muted: true, hostAudio: true } })
    await host.trigger('click')
    await flushPromises()
    expect(bridge.updateSession).toHaveBeenLastCalledWith('active-session', {
      kind: 'audio', volume: 40, muted: true, device: '', hostAudio: true,
    })
    expect(host.attributes('aria-checked')).toBe('false')
    expect(panel!.get('[role="switch"][aria-label="本机静音"]').attributes('aria-checked')).toBe('true')
    await backToMenu()
    await openPage('peripherals')
    vi.mocked(bridge.updateSession).mockResolvedValueOnce({ ...session, preferences: { ...defaultStream(), mouseMode: 'game' } })
    await panel!.get('[aria-label="鼠标模式"]').findAll('button')[1]!.trigger('click')
    await flushPromises()
    expect(bridge.updateSession).toHaveBeenLastCalledWith('active-session', { kind: 'mouse', mode: 'game' })
    await backToMenu()
    await openPage('tools')
    const performance = panel!.get('[role="switch"][aria-label="性能监测"]')
    await performance.trigger('click')
    await flushPromises()
    expect(invoke).toHaveBeenLastCalledWith('set_session_performance_enabled', { sessionId: 'active-session', enabled: true })
    expect(performance.attributes('aria-checked')).toBe('true')
    await performance.trigger('click')
    await flushPromises()
    expect(invoke).toHaveBeenLastCalledWith('set_session_performance_enabled', { sessionId: 'active-session', enabled: false })
    expect(performance.attributes('aria-checked')).toBe('false')
  })
})
