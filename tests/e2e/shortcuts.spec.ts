import { test, expect, type Page } from '@playwright/test'
import { desktopState, desktopWindow, streamingState } from './windows'
import { shortcutActions } from '../../src/shortcuts'

const button = (page: Page, name: string) => page.getByRole('button', { name, exact: true })

async function listenForActions(page: Page) {
  await page.evaluate(() => {
    window.addEventListener('test-shortcut', event => {
      const { action, sessionId } = (event as CustomEvent).detail
      document.body.dataset.actions = (document.body.dataset.actions || '') + (sessionId || 'main') + '/' + action + ' '
    })
  })
}

test('按功能添加快捷键，拦截重复和保留键，主窗口按新组合执行，支持单项重置和移除', async ({ page }) => {
  await desktopWindow(page, 'main', desktopState())
  await page.goto('/#/settings')
  await listenForActions(page)
  await page.getByRole('tab', { name: '远控' }).click()
  const dialog = page.getByRole('dialog')
  const save = button(page, '保存')
  const add = button(page, '添加快捷键')
  const mouse = button(page, '更改鼠标切换快捷键')
  const reset = button(page, '重置鼠标切换快捷键')
  const mute = button(page, '更改被控端静音运行快捷键')
  await expect(reset).toBeDisabled()
  await add.click()
  const picker = dialog.getByRole('combobox', { name: '功能' })
  await expect(picker.locator('option')).toHaveCount(shortcutActions.length - 3)
  await picker.selectOption('hostMute')
  await expect(button(page, '录制快捷键')).toBeFocused()
  await page.keyboard.press('Control+Alt+Shift+d')
  await expect(dialog.getByRole('alert')).toContainText('退出远控')
  await expect(save).toBeDisabled()
  await page.keyboard.press('Control+Alt+Shift+F12')
  await expect(dialog.getByRole('alert')).toContainText('紧急解除')
  await page.keyboard.press('Control+Shift+Digit4')
  await save.click()
  await expect(mute).toHaveText('Ctrl + Shift + 4')
  await mouse.click()
  await page.keyboard.press('F8')
  await page.keyboard.press('Enter')
  await expect(mouse).toHaveText('F8')
  await expect(page.locator('body')).not.toHaveAttribute('data-actions')
  await page.keyboard.press('F8')
  await page.keyboard.press('Control+Shift+Digit4')
  await expect(page.locator('body')).toHaveAttribute('data-actions', 'main/mouse main/hostMute ')
  await reset.click()
  await expect(mouse).toHaveText('Ctrl + Alt + Shift + Z')
  await expect(mute).toHaveText('Ctrl + Shift + 4')
  await button(page, '移除被控端静音运行快捷键').click()
  await expect(mute).toHaveCount(0)
  await page.keyboard.press('F8')
  await page.keyboard.press('Control+Shift+Digit4')
  await expect(page.locator('body')).toHaveAttribute('data-actions', 'main/mouse main/hostMute ')
})

test('最小窗口可添加和取消全屏快捷键，全部恢复默认前需确认', async ({ page }) => {
  await page.setViewportSize({ width: 620, height: 380 })
  await page.goto('/#/settings')
  await page.getByRole('tab', { name: '远控' }).click()
  const add = button(page, '添加快捷键')
  const fullscreen = button(page, '更改全屏 / 退出全屏快捷键')
  await add.click()
  await page.getByRole('dialog').getByRole('combobox').selectOption('fullscreen')
  await button(page, '录制快捷键').click()
  await page.keyboard.press('F11')
  await button(page, '保存').click()
  await expect(fullscreen).toHaveText('F11')
  await fullscreen.click()
  await page.keyboard.press('F7')
  await page.keyboard.press('Escape')
  await expect(fullscreen).toHaveText('F11')
  await button(page, '全部恢复默认').click()
  await button(page, '取消').click()
  await expect(fullscreen).toBeVisible()
  await button(page, '全部恢复默认').click()
  await button(page, '恢复默认').click()
  await expect(fullscreen).toHaveCount(0)
  expect(await page.locator('.workspace').evaluate(e => e.scrollWidth <= e.clientWidth + 1)).toBe(true)
})

test('重置被占用的默认键时保留两项，临时保存失败可直接重试', async ({ page }) => {
  const state = desktopState()
  state.preferences.shortcuts.fullscreen = state.preferences.shortcuts.mouse
  state.preferences.shortcuts.mouse = { key: 'F8', ctrl: false, alt: false, shift: false }
  await desktopWindow(page, 'main', state)
  await page.goto('/#/settings')
  await page.getByRole('tab', { name: '远控' }).click()
  const mouse = button(page, '更改鼠标切换快捷键')
  const fullscreen = button(page, '更改全屏 / 退出全屏快捷键')
  await button(page, '重置鼠标切换快捷键').click()
  await expect(page.getByText(/无法重置.*全屏/)).toBeVisible()
  await expect(mouse).toHaveText('F8')
  await expect(fullscreen).toHaveText('Ctrl + Alt + Shift + Z')
  await page.evaluate(() => {
    const bridge = (window as any).__TAURI_INTERNALS__
    const invoke = bridge.invoke
    bridge.invoke = async (name: string, args: object) => {
      if (name !== 'save_shortcuts') return invoke(name, args)
      bridge.invoke = invoke
      throw { code: 'BUSY', message: '正在重连，请稍后重试。' }
    }
  })
  await fullscreen.click()
  await page.keyboard.press('F11')
  await button(page, '保存').click()
  const dialog = page.getByRole('dialog')
  await expect(dialog.getByRole('alert')).toContainText('稍后重试')
  await expect(button(page, '录制快捷键')).toHaveText('F11')
  await button(page, '保存').click()
  await expect(fullscreen).toHaveText('F11')
  await button(page, '重置鼠标切换快捷键').click()
  await expect(mouse).toHaveText('Ctrl + Alt + Shift + Z')
  await expect(fullscreen).toHaveText('F11')
})

test('悬浮球将快捷键发给所在会话，调整音量时不抢按键', async ({ page }) => {
  const state = streamingState()
  state.preferences.shortcuts.mute = { key: 'M', ctrl: true, alt: false, shift: false }
  await desktopWindow(page, 'session-controls', state)
  await page.goto('/')
  await listenForActions(page)
  await button(page, '打开会话悬浮球设置').click()
  await button(page, '声音').click()
  await page.keyboard.press('Control+m')
  await expect(page.locator('body')).toHaveAttribute('data-actions', 'test-session/mute ')
  await page.getByRole('slider', { name: '音量' }).focus()
  await page.keyboard.press('Control+m')
  await expect(page.locator('body')).toHaveAttribute('data-actions', 'test-session/mute ')
})
