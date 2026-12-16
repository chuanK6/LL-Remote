import { test, expect } from '@playwright/test'
import { readFileSync } from 'node:fs'

const login = readFileSync('src-tauri/src/signin-login.js', 'utf8')
const submit = readFileSync('src-tauri/src/signin-submit.js', 'utf8')

test('late official form is filled once and remains usable after a failed reply', async ({ page }) => {
  let attempts = 0
  await page.route('https://www.natpierce.cn/**', route => {
    if (route.request().method() === 'POST') {
      attempts++
      return route.fulfill({ json: { code: 400 } })
    }
    return route.fulfill({ contentType: 'text/html', body: '<main></main>' })
  })
  await page.goto('https://www.natpierce.cn/pc/login/login.html')
  await page.evaluate(source => {
    const start = eval('(' + source + ')')
    start(null)
    start({ username: '+861234', password: 'fixture' })
    start({ username: '+861234', password: 'fixture' })
    setTimeout(() => {
      document.body.innerHTML = '<form class="login"><input id="username"><input id="password" type="password"></form>'
    }, 300)
  }, login)
  await expect(page.getByRole('status')).toContainText('手动登录')
  await expect(page.locator('#username')).toHaveValue('1234')
  await expect(page.locator('#password')).toHaveValue('fixture')
  expect(attempts).toBe(1)
  await page.goto('https://www.natpierce.cn/pc/sign/index.html')
  await page.evaluate(source => {
    eval(source)
    eval(source)
    setTimeout(() => {
      const button = document.createElement('button')
      button.id = 'qiandao'
      button.disabled = true
      button.textContent = '0'
      button.onclick = () => { button.textContent = String(Number(button.textContent) + 1) }
      document.body.append(button)
      setTimeout(() => { button.disabled = false }, 300)
    }, 200)
  }, submit)
  await expect(page.locator('#qiandao')).toHaveText('1')
})

test('same-name split requires a note and follows the new device after history eviction', async ({ page }) => {
  await page.goto('/#/history/record/preview-record-1')
  await expect(page.locator('.device-header')).toBeVisible()
  await page.evaluate(async () => {
    const loadModule = (path: string) => import(/* @vite-ignore */ path)
    const app = (await loadModule('/src/stores/app.ts')).useAppStore()
    const bridge = (await loadModule('/src/bridge.ts')).bridge
    const id = app.snapshot.history[0].deviceId
    const session = { ...app.snapshot.session, id: 'attempt', requestedDeviceId: id, deviceId: id,
      stage: 'awaitingHostIdentity', hostIdentityPrompt: { hostName: 'Office', recentDeviceName: 'Office', lastConnectedAt: null } }
    bridge.hostIdentityDecision = async (attempt: string, same: boolean, note: string) => {
      if (attempt !== 'attempt' || same || note !== '书房') throw Error('unexpected decision')
      app.snapshot.session = { ...session, stage: 'streaming', deviceId: 'split', hostIdentityPrompt: null }
      setTimeout(() => {
        app.snapshot.devices = [...app.snapshot.devices, { ...app.snapshot.devices[0], id: 'split', note }]
        app.snapshot.history = []
      }, 100)
    }
    app.snapshot.session = session
  })
  const dialog = page.getByRole('dialog', { name: '发现同名设备' })
  await expect(dialog).toBeVisible()
  await dialog.getByText('不是，分别保存').click()
  await dialog.getByText('保存备注并继续').click()
  await expect(dialog.getByRole('alert')).toBeVisible()
  await dialog.locator('textarea').fill('书房')
  await dialog.getByText('保存备注并继续').click()
  await expect(page).toHaveURL(/device\/split$/)
  await expect(page.locator('.device-note')).toHaveText('书房')
})
