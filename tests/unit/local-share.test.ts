import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { flushPromises, mount, type VueWrapper } from '@vue/test-utils'
import { createPinia, setActivePinia } from 'pinia'
import { createMemoryHistory, createRouter } from 'vue-router'
import { bridge } from '../../src/bridge'
import { previewSnapshot } from '../../src/preview'
import { formatLocalShare } from '../../src/local-share'
import { useAppStore } from '../../src/stores/app'
import type { AppSnapshot } from '../../src/types'
import AssistPage from '../../src/pages/AssistPage.vue'
import AppsPage from '../../src/pages/AppsPage.vue'

vi.mock('../../src/bridge', () => ({
  native: true,
  bridge: {
    localServerPasswords: vi.fn(), acceptControl: vi.fn(), connect: vi.fn(), retryAnnotationHost: vi.fn(),
    openAdvanced: vi.fn(), savePreferences: vi.fn(), saveStream: vi.fn(), audioOutputs: vi.fn(),
    sunshineSettings: vi.fn(), sunshineControl: vi.fn(), sunshinePair: vi.fn(),
  },
}))

const writeText = vi.fn()
const originalClipboard = Object.getOwnPropertyDescriptor(navigator, 'clipboard')
let wrapper: VueWrapper | undefined

beforeEach(() => {
  vi.resetAllMocks()
  Object.defineProperty(navigator, 'clipboard', { configurable: true, value: { writeText } })
  writeText.mockResolvedValue(undefined)
  vi.mocked(bridge.localServerPasswords).mockResolvedValue({ connectionPassword: 'fixture-connection', webPassword: 'fixture-web-only' })
})

afterEach(() => {
  wrapper?.unmount()
  wrapper = undefined
  if (originalClipboard) Object.defineProperty(navigator, 'clipboard', originalClipboard)
  else Reflect.deleteProperty(navigator, 'clipboard')
})

function sharingSnapshot() {
  const snapshot = previewSnapshot()
  Object.assign(snapshot.account, { localCode: '12345678', localVpnAddress: '10.9.0.1', serverRunning: true })
  snapshot.preferences.acceptControl = true
  snapshot.sunshine.running = true
  snapshot.sunshine.ready = true
  return snapshot
}

function passwordInputSnapshot(username: string) {
  const snapshot = sharingSnapshot()
  snapshot.account.username = username
  snapshot.account.serverRunning = false
  snapshot.preferences.acceptControl = false
  return snapshot
}

async function render(path: string, snapshot: AppSnapshot, attach = false) {
  const pinia = createPinia()
  setActivePinia(pinia)
  const app = useAppStore()
  app.apply(snapshot)
  const router = createRouter({
    history: createMemoryHistory(),
    routes: [{ path: '/assist', component: AssistPage }, { path: '/app/:app', component: AppsPage }],
  })
  await router.push(path)
  await router.isReady()
  wrapper = mount(path.startsWith('/app/') ? AppsPage : AssistPage, { ...(attach ? { attachTo: document.body } : {}), global: { plugins: [pinia, router] } })
  await flushPromises()
  return { app, page: wrapper, pinia, router }
}

describe('本机协助信息分享', () => {
  it('显示隐私屏实际监听端点，打开日志不重启服务', async () => {
    const snapshot = sharingSnapshot()
    snapshot.annotationHost = { ready: true, address: '10.6.22.1', port: 48020, error: null }
    const { page } = await render('/assist', snapshot)
    const row = page.get('.annotation-ready')
    expect(row.text()).toContain('正在监听 TCP 10.6.22.1:48020')
    await row.findAll('button')[1]!.trigger('click')
    expect(bridge.openAdvanced).toHaveBeenCalledWith('logs')
    expect(bridge.retryAnnotationHost).not.toHaveBeenCalled()
    expect(bridge.acceptControl).not.toHaveBeenCalled()
  })
  it('接受控制期间连续快照保持标注提示、密码显示、焦点和滚动位置', async () => {
    const snapshot = sharingSnapshot()
    snapshot.annotationHost = { ready: false, port: 48020, error: '测试标注规则失败' }
    const { app, page } = await render('/assist', snapshot, true)
    await page.get('[aria-label="显示当前连接密码"]').trigger('click')
    const field = page.get<HTMLInputElement>('[aria-label="当前本机连接密码"]')
    field.element.focus()
    page.element.scrollTop = 80
    const warning = page.get('.annotation-notice').element
    for (let tick = 0; tick < 8; tick++) {
      const update = structuredClone(snapshot)
      update.account.updatedAt = `2026-12-02T12:00:${tick.toString().padStart(2, '0')}Z`
      app.apply(update)
      await flushPromises()
      expect(page.get('.annotation-notice').element).toBe(warning)
      expect(page.get<HTMLInputElement>('[aria-label="当前本机连接密码"]').element).toBe(field.element)
      expect(field.attributes('type')).toBe('text')
      expect(document.activeElement).toBe(field.element)
      expect(page.element.scrollTop).toBe(80)
      expect(app.loading).toBe(false)
    }
    expect(bridge.localServerPasswords).toHaveBeenCalledTimes(1)
  })

  it('显式重试只调用标注命令，完成前保留原错误并防止重复提交', async () => {
    const snapshot = sharingSnapshot()
    snapshot.annotationHost = { ready: false, port: 48020, error: '测试标注规则失败' }
    const { app, page } = await render('/assist', snapshot)
    let finish!: (value: AppSnapshot) => void
    vi.mocked(bridge.retryAnnotationHost).mockImplementationOnce(() => new Promise(resolve => { finish = resolve }))
    const retry = page.get('.annotation-notice button')
    await retry.trigger('click')
    await flushPromises()
    expect(page.get('.annotation-notice').text()).toContain('测试标注规则失败')
    expect(retry.attributes('disabled')).toBeDefined()
    await retry.trigger('click')
    expect(bridge.retryAnnotationHost).toHaveBeenCalledTimes(1)
    expect(bridge.acceptControl).not.toHaveBeenCalled()
    expect(bridge.sunshineControl).not.toHaveBeenCalled()
    const recovered = structuredClone(snapshot)
    recovered.annotationHost = { ready: true, port: 48020, error: null }
    finish(recovered)
    await flushPromises()
    expect(page.find('.annotation-notice').exists()).toBe(false)
    expect(app.snapshot.preferences.acceptControl).toBe(true)
  })

  it('首次登录和同账号短暂认证变化保留未提交密码', async () => {
    const snapshot = passwordInputSnapshot('account-a')
    snapshot.account.authenticated = false
    snapshot.account.username = null
    const { app, page } = await render('/assist', snapshot)
    await page.get('#localAssistPassword').setValue('account-a-first-draft')
    await page.get('#assistWebPassword').setValue('account-a-first-web')
    app.apply(passwordInputSnapshot('account-a'))
    await flushPromises()
    for (const username of ['account-a', null]) {
      const transient = passwordInputSnapshot('account-a')
      transient.account.authenticated = false
      transient.account.username = username
      app.apply(transient)
      await flushPromises()
      app.apply(passwordInputSnapshot('account-a'))
      await flushPromises()
      expect(page.get<HTMLInputElement>('#localAssistPassword').element.value).toBe('account-a-first-draft')
      expect(page.get<HTMLInputElement>('#assistWebPassword').element.value).toBe('account-a-first-web')
    }
  })

  it('真实切换账号清除旧草稿并读取新账号保存的密码', async () => {
    const { app, page } = await render('/assist', passwordInputSnapshot('account-a'))
    await page.get('#localAssistPassword').setValue('account-a-unsubmitted')
    await page.get('#assistWebPassword').setValue('account-a-unsubmitted-web')
    vi.mocked(bridge.localServerPasswords).mockResolvedValue({ connectionPassword: 'account-b-saved', webPassword: 'account-b-web' })
    app.apply(passwordInputSnapshot('account-b'))
    await flushPromises()
    expect(page.get<HTMLInputElement>('#localAssistPassword').element.value).toBe('account-b-saved')
    expect(page.get<HTMLInputElement>('#assistWebPassword').element.value).toBe('account-b-web')
  })

  it('离开协助页期间切换账号不会恢复上一账号草稿', async () => {
    const { app, page, pinia, router } = await render('/assist', passwordInputSnapshot('account-a'))
    await page.get('#localAssistPassword').setValue('account-a-away-draft')
    await page.get('#assistWebPassword').setValue('account-a-away-web')
    page.unmount()
    await router.push('/app/jiaoyue')
    app.apply(passwordInputSnapshot('account-b'))
    vi.mocked(bridge.localServerPasswords).mockResolvedValue({ connectionPassword: 'account-b-saved', webPassword: 'account-b-web' })
    await router.push('/assist')
    wrapper = mount(AssistPage, { global: { plugins: [pinia, router] } })
    await flushPromises()
    expect(wrapper.get<HTMLInputElement>('#localAssistPassword').element.value).toBe('account-b-saved')
    expect(wrapper.get<HTMLInputElement>('#assistWebPassword').element.value).toBe('account-b-web')
  })

  it('旧账号迟到密码不会恢复旧草稿或覆盖新账号编辑', async () => {
    let finishA!: (value: { connectionPassword: string; webPassword: string }) => void
    let finishB!: (value: { connectionPassword: string; webPassword: string }) => void
    vi.mocked(bridge.localServerPasswords).mockImplementationOnce(() => new Promise(resolve => { finishA = resolve }))
    const { app, page } = await render('/assist', passwordInputSnapshot('account-a'))
    await page.get('#localAssistPassword').setValue('account-a-pending-draft')
    await page.get('#assistWebPassword').setValue('account-a-pending-web')
    vi.mocked(bridge.localServerPasswords).mockImplementationOnce(() => new Promise(resolve => { finishB = resolve }))
    app.apply(passwordInputSnapshot('account-b'))
    await flushPromises()
    expect(page.get<HTMLInputElement>('#localAssistPassword').element.value).toBe('')
    expect(page.get<HTMLInputElement>('#assistWebPassword').element.value).toBe('')
    await page.get('#localAssistPassword').setValue('account-b-new-draft')
    await page.get('#assistWebPassword').setValue('')
    finishA({ connectionPassword: 'account-a-old-saved', webPassword: 'account-a-old-web' })
    await flushPromises()
    expect(bridge.localServerPasswords).toHaveBeenCalledTimes(2)
    expect(page.get<HTMLInputElement>('#localAssistPassword').element.value).toBe('account-b-new-draft')
    expect(page.get<HTMLInputElement>('#assistWebPassword').element.value).toBe('')
    finishB({ connectionPassword: 'account-b-saved', webPassword: 'account-b-web' })
    await flushPromises()
    expect(page.get<HTMLInputElement>('#localAssistPassword').element.value).toBe('account-b-new-draft')
    expect(page.get<HTMLInputElement>('#assistWebPassword').element.value).toBe('')
  })

  it('旧账号读取失败后继续处理新账号排队的密码读取', async () => {
    let failA!: (error: unknown) => void
    vi.mocked(bridge.localServerPasswords).mockImplementationOnce(() => new Promise((_, reject) => { failA = reject }))
    const snapshot = sharingSnapshot()
    snapshot.account.username = 'account-a'
    const { app, page } = await render('/assist', snapshot)
    vi.mocked(bridge.localServerPasswords).mockResolvedValue({ connectionPassword: 'account-b-saved', webPassword: 'account-b-web' })
    const next = sharingSnapshot()
    next.account.username = 'account-b'
    app.apply(next)
    await flushPromises()
    failA({ code: 'HOST_TIMEOUT' })
    await flushPromises()
    expect(bridge.localServerPasswords).toHaveBeenCalledTimes(2)
    expect(page.get<HTMLInputElement>('[aria-label="当前本机连接密码"]').element.value).toBe('account-b-saved')
  })

  it('旧账号迟到的开启结果不会恢复旧账号或解除新草稿保护', async () => {
    const { app, page } = await render('/assist', passwordInputSnapshot('account-a'))
    await page.get('#localAssistPassword').setValue('account-a-submitted')
    let finish!: (value: AppSnapshot) => void
    vi.mocked(bridge.acceptControl).mockImplementationOnce(() => new Promise(resolve => { finish = resolve }))
    await page.get('[aria-label="启用本机接受控制"]').trigger('click')
    vi.mocked(bridge.localServerPasswords).mockResolvedValue({ connectionPassword: 'account-b-saved', webPassword: 'account-b-web' })
    app.apply(passwordInputSnapshot('account-b'))
    await flushPromises()
    await page.get('#localAssistPassword').setValue('account-b-pending-draft')
    await page.get('#assistWebPassword').setValue('account-b-pending-web')
    const accepted = sharingSnapshot()
    accepted.account.username = 'account-a'
    finish(accepted)
    await flushPromises()
    expect(app.snapshot.account.username).toBe('account-b')
    expect(app.snapshot.preferences.acceptControl).toBe(false)
    app.snapshot.account.serverRunning = true
    await flushPromises()
    expect(page.get<HTMLInputElement>('#localAssistPassword').element.value).toBe('account-b-pending-draft')
    expect(page.get<HTMLInputElement>('#assistWebPassword').element.value).toBe('account-b-pending-web')
  })

  it('后台连续替换快照时保留首次编辑的连接密码和页面密码', async () => {
    const snapshot = sharingSnapshot()
    snapshot.preferences.acceptControl = false
    snapshot.account.serverRunning = false
    const { app, page } = await render('/assist', snapshot)
    await page.get('#localAssistPassword').setValue('first-draft-connection')
    await page.get('#assistWebPassword').setValue('first-draft-web')
    for (let tick = 1; tick <= 3; tick++) {
      const update = structuredClone(snapshot)
      update.account.updatedAt = `2026-11-22T12:00:0${tick}Z`
      app.apply(update)
      await flushPromises()
      expect(page.get<HTMLInputElement>('#localAssistPassword').element.value).toBe('first-draft-connection')
      expect(page.get<HTMLInputElement>('#assistWebPassword').element.value).toBe('first-draft-web')
    }
  })

  it('迟到的已保存密码不会覆盖正在编辑或有意清空的输入', async () => {
    const snapshot = sharingSnapshot()
    snapshot.preferences.acceptControl = false
    snapshot.account.serverRunning = false
    let finish!: (value: { connectionPassword: string; webPassword: string }) => void
    vi.mocked(bridge.localServerPasswords).mockImplementationOnce(() => new Promise(resolve => { finish = resolve }))
    const { page } = await render('/assist', snapshot)
    await page.get('#localAssistPassword').setValue('new-draft')
    await page.get('#assistWebPassword').setValue('temporary')
    await page.get('#assistWebPassword').setValue('')
    finish({ connectionPassword: 'old-saved', webPassword: 'old-web-saved' })
    await flushPromises()
    expect(page.get<HTMLInputElement>('#localAssistPassword').element.value).toBe('new-draft')
    expect(page.get<HTMLInputElement>('#assistWebPassword').element.value).toBe('')
  })

  it('切到其他页面再回来保留尚未提交的本机密码草稿', async () => {
    const snapshot = sharingSnapshot()
    snapshot.preferences.acceptControl = false
    snapshot.account.serverRunning = false
    const { page, pinia, router } = await render('/assist', snapshot)
    await page.get('#localAssistPassword').setValue('return-draft-connection')
    await page.get('#assistWebPassword').setValue('return-draft-web')
    page.unmount()
    await router.push('/app/jiaoyue')
    await router.push('/assist')
    wrapper = mount(AssistPage, { global: { plugins: [pinia, router] } })
    await flushPromises()
    expect(wrapper.get<HTMLInputElement>('#localAssistPassword').element.value).toBe('return-draft-connection')
    expect(wrapper.get<HTMLInputElement>('#assistWebPassword').element.value).toBe('return-draft-web')
  })

  it('开启操作返回时保留用户在请求期间新改的密码草稿', async () => {
    const snapshot = sharingSnapshot()
    snapshot.preferences.acceptControl = false
    snapshot.account.serverRunning = false
    const { app, page } = await render('/assist', snapshot)
    await page.get('#localAssistPassword').setValue('submitted-connection')
    await page.get('#assistWebPassword').setValue('submitted-web')
    let finish!: (value: AppSnapshot) => void
    vi.mocked(bridge.acceptControl).mockImplementationOnce(() => new Promise(resolve => { finish = resolve }))
    await page.get('[aria-label="启用本机接受控制"]').trigger('click')
    await page.get('#localAssistPassword').setValue('later-connection')
    await page.get('#assistWebPassword').setValue('later-web')
    vi.mocked(bridge.localServerPasswords).mockResolvedValue({ connectionPassword: 'submitted-connection', webPassword: 'submitted-web' })
    finish(sharingSnapshot())
    await flushPromises()
    app.apply(snapshot)
    await flushPromises()
    expect(page.get<HTMLInputElement>('#localAssistPassword').element.value).toBe('later-connection')
    expect(page.get<HTMLInputElement>('#assistWebPassword').element.value).toBe('later-web')
  })

  it('用户点击后一次复制访问码、当前连接密码和真实组网地址，排除管理页面密码', async () => {
    const snapshot = sharingSnapshot()
    const { page } = await render('/assist', snapshot)
    const field = page.get<HTMLInputElement>('[aria-label="当前本机连接密码"]')
    expect(field.attributes('type')).toBe('password')
    expect(page.get('[aria-label="本机访问码"]').text()).toBe('12345678')
    expect(page.get('[aria-label="本机组网地址"]').text()).toBe('10.9.0.1')
    expect(writeText).not.toHaveBeenCalled()

    await page.get('[aria-label="显示当前连接密码"]').trigger('click')
    expect(field.attributes('type')).toBe('text')
    expect(field.element.value).toBe('fixture-connection')
    await page.findAll('button').find(b=>b.text()==='全部复制')!.trigger('click')
    await flushPromises()
    expect(writeText).toHaveBeenCalledWith('访问码：12345678\n连接密码：fixture-connection\n组网地址：10.9.0.1')
    expect(writeText.mock.calls[0][0]).not.toContain('fixture-web-only')
    expect(JSON.stringify(snapshot)).not.toContain('fixture-connection')
  })

  it('地址尚未取得时显示等待状态并阻止复制不完整的连接信息', async () => {
    const snapshot = sharingSnapshot()
    Object.assign(snapshot.account, { localVpnAddress: null })
    const { page } = await render('/assist', snapshot)
    expect(page.get('[aria-label="本机组网地址"]').text()).toBe('正在读取组网地址')
    const copy = page.findAll('button').find(b=>b.text()==='全部复制')!
    expect(copy.attributes('disabled')).toBeDefined()
    await copy.trigger('click')
    expect(writeText).not.toHaveBeenCalled()
  })

  it('开启接受控制后重新读取生效密码，不复制开启前的旧值', async () => {
    const snapshot = sharingSnapshot()
    snapshot.preferences.acceptControl = false
    snapshot.account.serverRunning = false
    const { page } = await render('/assist', snapshot)
    await page.get('#localAssistPassword').setValue('new-connection')
    const enabled = sharingSnapshot()
    vi.mocked(bridge.acceptControl).mockResolvedValueOnce(enabled)
    vi.mocked(bridge.localServerPasswords).mockResolvedValue({ connectionPassword: 'new-connection', webPassword: 'fixture-web-only' })
    await page.get('[aria-label="启用本机接受控制"]').trigger('click')
    await flushPromises()
    expect(bridge.acceptControl).toHaveBeenCalledWith(true, 'new-connection', 'fixture-web-only')
    expect(page.find('#localAssistPassword').exists()).toBe(false)
    await page.findAll('button').find(b=>b.text()==='全部复制')!.trigger('click')
    expect(writeText).toHaveBeenCalledWith('访问码：12345678\n连接密码：new-connection\n组网地址：10.9.0.1')
  })

  it('已退出账号时立即移除上一账号的可复制信息', async () => {
    const { app, page } = await render('/assist', sharingSnapshot())
    app.snapshot.account.authenticated = false
    await flushPromises()
    expect(page.get('[aria-label="本机访问码"]').text()).toBe('登录后读取访问码')
    expect(page.get('[aria-label="本机组网地址"]').text()).toBe('登录后读取组网地址')
    expect(page.find('[aria-label="当前本机连接密码"]').exists()).toBe(false)
    expect(page.findAll('button').find(b=>b.text()==='全部复制')!.attributes('disabled')).toBeDefined()
  })

  it('皎月连设置展示本机地址，并由用户显式点击复制', async () => {
    const { page } = await render('/app/jiaoyue', sharingSnapshot())
    expect(page.get('[aria-label="本机组网地址"]').text()).toBe('10.9.0.1')
    expect(writeText).not.toHaveBeenCalled()
    await page.findAll('button').find(b=>b.text()==='复制地址')!.trigger('click')
    expect(writeText).toHaveBeenCalledWith('10.9.0.1')
  })

  it('Moonlight 自动读取本机播放设备，保留离线偏好，刷新失败可以重试', async () => {
    const snapshot = previewSnapshot()
    snapshot.devices[0].preferences.audioDevice = '旧音箱'
    const devices = ['扬声器 (USB)', '耳机']
    vi.mocked(bridge.audioOutputs).mockRejectedValueOnce(new Error()).mockResolvedValue({ devices, defaultDevice: devices[0] })
    vi.mocked(bridge.saveStream).mockImplementation(async (_, preferences) => {
      snapshot.devices[0].preferences = preferences
      return structuredClone(snapshot)
    })
    const { page } = await render('/app/moonlight', snapshot)
    const output = page.get<HTMLSelectElement>('select[aria-label="音频输出设备"]')
    expect(output.element.value).toBe('旧音箱')
    expect(page.text()).toContain('读取失败，请刷新重试')
    await page.get('[aria-label="刷新输出设备"]').trigger('click')
    await flushPromises()
    expect(page.text()).toContain('未检测到已选设备')
    expect(output.text()).toContain('系统默认设备 · 扬声器 (USB)')
    expect(bridge.saveStream).not.toHaveBeenCalled()
    await output.setValue('耳机')
    await flushPromises()
    expect(bridge.saveStream).toHaveBeenCalledWith(snapshot.devices[0].id, expect.objectContaining({ audioDevice: '耳机' }))
    await output.setValue('')
    await flushPromises()
    expect(snapshot.devices[0].preferences.audioDevice).toBe('')
  })

  it('Sunshine 设置读取设备选项并保存选择，手柄默认使用所有驱动和 Xbox 360', async () => {
    const snapshot = previewSnapshot()
    snapshot.sunshine.devices = {
      outputs: [{ value: '\\\\.\\DISPLAY1', label: '\\\\.\\DISPLAY1' }],
      audioSinks: [{ value: 'endpoint-id', label: '扬声器' }],
      adapters: [{ value: 'NVIDIA GPU', label: 'NVIDIA GPU' }],
    }
    vi.mocked(bridge.sunshineSettings).mockResolvedValue(snapshot)
    const { page } = await render('/app/sunshine', snapshot)

    const output = page.get<HTMLSelectElement>('[aria-label="采集显示器"]')
    expect(output.text()).toContain('DISPLAY1')
    expect(page.get<HTMLSelectElement>('[aria-label="Sunshine 音频设备"]').text()).toContain('扬声器')
    expect(page.get<HTMLSelectElement>('[aria-label="Sunshine 显卡适配器"]').text()).toContain('NVIDIA GPU')
    expect(page.get<HTMLSelectElement>('[aria-label="Sunshine 手柄驱动"]').element.value).toBe('all')
    expect(page.get<HTMLSelectElement>('[aria-label="Sunshine 手柄类型"]').element.value).toBe('x360')

    await output.setValue('\\\\.\\DISPLAY1')
    await flushPromises()
    expect(bridge.sunshineSettings).toHaveBeenCalledWith(expect.objectContaining({ outputName: '\\\\.\\DISPLAY1' }), false)
  })

  it('密码中的空格和符号原样保留，缺少任一分享字段时不生成完整分享文本', () => {
    expect(formatLocalShare({ accessCode: '12345678', connectionPassword: '  exact $()" password  ', vpnAddress: '10.9.0.1' })).toContain('连接密码：  exact $()" password  \n')
    expect(formatLocalShare({ accessCode: '12345678', connectionPassword: '', vpnAddress: '10.9.0.1' })).toBeNull()
    expect(formatLocalShare({ accessCode: null, connectionPassword: 'fixture', vpnAddress: '10.9.0.1' })).toBeNull()
  })
})
