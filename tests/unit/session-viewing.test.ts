import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { invoke } from '@tauri-apps/api/core'
import { flushPromises, mount, type VueWrapper } from '@vue/test-utils'
import { bridge } from '../../src/bridge'
import { defaultStream, emptySession, type SessionSnapshot } from '../../src/types'
import SessionPanel from '../../src/pages/SessionPanel.vue'

vi.mock('../../src/bridge', () => ({
  native: true,
  bridge: { session: vi.fn(), updateSession: vi.fn(), listenSession: vi.fn().mockResolvedValue(() => {}) },
}))
vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn().mockResolvedValue(false) }))
vi.mock('@tauri-apps/api/window', () => ({ getCurrentWindow: () => ({ onFocusChanged: vi.fn().mockResolvedValue(() => {}) }) }))

let panel: VueWrapper | undefined
beforeEach(() => { vi.mocked(invoke).mockResolvedValue(false) })
afterEach(() => { panel?.unmount(); panel = undefined; vi.clearAllMocks(); document.documentElement.classList.remove('session-window') })

async function openPanel(overrides: Partial<SessionSnapshot> = {}) {
  const session = { ...emptySession(), id: 'active-session', stage: 'streaming', preferences: defaultStream(), ...overrides }
  vi.mocked(bridge.session).mockResolvedValue(session)
  panel = mount(SessionPanel, { global: { stubs: { StreamQuality: true } } })
  await flushPromises()
  await panel.get('.session-ball').trigger('click')
  await flushPromises()
  return session
}

describe('悬浮球操作模式', () => {
  it('连接失败时重连标注，只提交标注操作并在就绪后启用画笔', async () => {
    const session=await openPanel({ viewing:true, annotation:{...emptySession().annotation,message:'标注配对证书握手超时'} })
    const retry=panel!.findAll('button').find(button=>button.text()==='重连标注')!
    expect(panel!.text()).toContain('握手超时')
    let finish!: (value: typeof session)=>void
    vi.mocked(bridge.updateSession).mockImplementationOnce(()=>new Promise(resolve=>{finish=resolve}))
    await retry.trigger('click')
    expect(bridge.updateSession).toHaveBeenCalledWith('active-session',{kind:'annotation',action:'retry'})
    expect(retry.attributes('disabled')).toBeDefined()
    finish({...session,annotation:{...session.annotation,available:true,message:null}})
    await flushPromises()
    expect(panel!.findAll('button').some(button=>button.text()==='重连标注')).toBe(false)
    expect(panel!.get('[aria-label="观看工具"]').findAll('button')[0]!.attributes('disabled')).toBeUndefined()
    expect(panel!.get('[aria-label="操作模式"]').findAll('button')[1]!.attributes('aria-pressed')).toBe('true')
  })
  it('采集兼容路径仍提供画笔，不把排除采集失败当作标注不可用', async () => {
    await openPanel({ viewing: true, annotation: { ...emptySession().annotation, available: true, renderMode: 'captured' } })
    expect(panel!.get('[aria-label="标注与画面浏览"]').text()).toContain('笔迹随对方画面同步显示')
    expect(panel!.get('[aria-label="观看工具"]').findAll('button')[0]!.attributes('disabled')).toBeUndefined()
  })
  it('正常模式隐藏标注，观看但未认证时禁止画笔而保留本地浏览', async () => {
    const session = await openPanel()
    expect(panel!.find('[aria-label="标注与画面浏览"]').exists()).toBe(false)
    vi.mocked(bridge.updateSession).mockResolvedValueOnce({ ...session, viewing: true })
    await panel!.get('[aria-label="操作模式"]').findAll('button')[1]!.trigger('click')
    await flushPromises()
    const tools = panel!.get('[aria-label="观看工具"]').findAll('button')
    expect(tools[0]!.attributes('disabled')).toBeDefined()
    expect(tools[1]!.attributes('disabled')).toBeUndefined()
    expect(panel!.get('[aria-label="放大画面"]').attributes('disabled')).toBeUndefined()
  })

  it('认证后使用画笔与缩放操作，失败时保持观看模式', async () => {
    const annotation = { ...emptySession().annotation, available: true, strokes: 1 }
    const session = await openPanel({ viewing: true, annotation })
    let acknowledge!: (value: typeof session) => void
    vi.mocked(bridge.updateSession).mockImplementationOnce(() => new Promise(resolve => { acknowledge = resolve }))
    const pen = panel!.get('[aria-label="观看工具"]').findAll('button')[0]!
    await pen.trigger('click')
    expect(pen.attributes('disabled')).toBeDefined()
    expect(bridge.updateSession).toHaveBeenCalledWith('active-session', { kind: 'annotation', action: 'pen' })
    acknowledge({ ...session, annotation: { ...annotation, tool: 'pen' } })
    await flushPromises()
    expect(pen.attributes('aria-pressed')).toBe('true')
    vi.mocked(bridge.updateSession).mockResolvedValueOnce({ ...session, annotation: { ...annotation, zoom: 1.25 } })
    await panel!.get('[aria-label="放大画面"]').trigger('click')
    await flushPromises()
    expect(panel!.get('[aria-label="画面缩放"]').text()).toContain('125%')
    vi.mocked(bridge.updateSession).mockRejectedValueOnce({ code: 'NETWORK_FAILED', message: '标注连接中断' })
    await panel!.findAll('button').find(button => button.text() === '清空标注')!.trigger('click')
    await flushPromises()
    expect(panel!.find('[aria-label="标注与画面浏览"]').exists()).toBe(true)
    expect(panel!.get('[aria-label="操作模式"]').findAll('button')[1]!.attributes('aria-pressed')).toBe('true')
    expect(panel!.text()).toContain('标注连接中断')
  })
  it('同一会话可从正常切到观看再切回，只有确认后更新选中状态', async () => {
    const session = await openPanel()
    let acknowledge!: (value: typeof session) => void
    vi.mocked(bridge.updateSession).mockImplementationOnce(() => new Promise(resolve => { acknowledge = resolve }))
    const modes = panel!.get('[aria-label="操作模式"]').findAll('button')
    await modes[1]!.trigger('click')
    expect(bridge.updateSession).toHaveBeenCalledWith('active-session', { kind: 'viewing', enabled: true })
    expect(modes[0]!.attributes('aria-pressed')).toBe('true')
    expect(modes[1]!.attributes('disabled')).toBeDefined()
    acknowledge({ ...session, viewing: true })
    await flushPromises()
    expect(modes[1]!.attributes('aria-pressed')).toBe('true')
    expect(panel!.get('[aria-label="鼠标模式"]').findAll('button').every(button => button.attributes('disabled') !== undefined)).toBe(true)
    vi.mocked(bridge.updateSession).mockResolvedValueOnce(session)
    await modes[0]!.trigger('click')
    await flushPromises()
    expect(bridge.updateSession).toHaveBeenLastCalledWith('active-session', { kind: 'viewing', enabled: false })
    expect(modes[0]!.attributes('aria-pressed')).toBe('true')
  })

  it('内核拒绝切换时保持原模式并显示错误', async () => {
    await openPanel()
    vi.mocked(bridge.updateSession).mockRejectedValueOnce({ code: 'PROTOCOL_UNSUPPORTED', message: '观看模式未确认' })
    const modes = panel!.get('[aria-label="操作模式"]').findAll('button')
    await modes[1]!.trigger('click')
    await flushPromises()
    expect(modes[0]!.attributes('aria-pressed')).toBe('true')
    expect(panel!.text()).toContain('观看模式未确认')
  })
})
