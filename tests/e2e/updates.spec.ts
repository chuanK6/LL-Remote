import { test, expect } from '@playwright/test'
import { desktopState, desktopWindow, streamingState } from './windows'
import type { UpdateInfo, UpdateProgress } from '../../src/types'

const release: UpdateInfo = {
  version: '1.2.3', publishedAt: '2027-01-02T03:04:05Z',
  installer: { size: 83886080, sha256: 'a'.repeat(64) },
  notes: '# LL远程 1.2.3\n## 下载\n| 文件 | 链接 |\n## 新增功能\n- **在线更新** 支持升级完成后自动打开。\n' +
    '- 保留安装位置和账号资料。\n- 下载过程中可以随时取消。\n'.repeat(8) +
    '<img src="https://example.org/no">[链接](https://example.org/)',
}

test('查看更新、取消下载、校验失败和重试，最小窗口仍可操作', async ({ page }) => {
  await desktopWindow(page, 'main', desktopState(), undefined, release)
  await page.goto('/#/settings?section=components')
  await page.getByTitle('查看升级详情').click()
  const dialog = page.getByRole('dialog', { name: '发现新版本 v1.2.3' })
  await expect(dialog).toContainText('80.0 MB')
  await expect(dialog).toContainText('在线更新 支持升级完成后自动打开')
  await expect(dialog.locator('img, a')).toHaveCount(0)
  await expect(dialog).not.toContainText('| 文件')
  await page.keyboard.press('Escape')
  await expect(dialog).not.toBeVisible()
  await page.getByRole('button', { name: '检查更新' }).click()
  await expect(dialog).toBeVisible()
  await page.evaluate(async () => {
    const file = '/src/bridge.ts'
    const { bridge } = await import(/* @vite-ignore */ file)
    let attempts = 0
    let rejectDownload: (value: unknown) => void
    let emit: (progress: UpdateProgress) => void
    bridge.listenUpdateProgress = async (handler: typeof emit) => { emit = handler; return () => {} }
    bridge.installUpdate = async (version: string, sha256: string) => {
      if (version !== '1.2.3' || sha256 !== 'a'.repeat(64)) throw Error()
      attempts++
      if (attempts === 2) throw { code: 'INVALID_INPUT', message: '校验失败' }
      if (attempts === 3) return
      emit({ phase: 'downloading', received: 41943040, total: 83886080 })
      return new Promise((_, reject) => { rejectDownload = reject })
    }
    bridge.cancelUpdate = async () => { rejectDownload({ code: 'CANCELED', message: '取消' }); return true }
  })
  await page.setViewportSize({ width: 620, height: 380 })
  const install = dialog.getByRole('button', { name: '在线更新并重启' })
  await expect(install).toBeInViewport({ ratio: 1 })
  await page.screenshot({ path: 'test-results/update-' + test.info().project.name + '.png', animations: 'disabled' })
  await install.click()
  await expect(dialog).toContainText('50%')
  await page.keyboard.press('Escape')
  await dialog.getByRole('button', { name: '取消下载' }).click()
  await expect(dialog).toContainText('已取消下载')
  await install.click()
  await expect(dialog.getByRole('alert')).toContainText('校验失败')
  await dialog.getByRole('button', { name: '重新检查' }).click()
  await install.click()
  await expect(dialog).toContainText('安装完成后将自动打开')
  await expect(dialog.getByRole('button')).toHaveCount(0)
})

for (const mode of ['portable', 'missing', 'busy', 'incoming']) {
  test('限制在线安装 ' + mode, async ({ page }) => {
    const state = mode === 'busy' ? streamingState() : desktopState()
    state.portable = mode === 'portable'
    const incoming = mode === 'incoming' ? { count: 1, deviceName: '测试', startedAt: '2027-01-02T00:00:00Z' } : undefined
    await desktopWindow(page, 'main', state, incoming, mode === 'missing' ? { ...release, installer: null } : release)
    await page.goto('/#/settings?section=components')
    await page.getByTitle('查看升级详情').click()
    const dialog = page.getByRole('dialog')
    await expect(dialog.getByRole('button', { name: 'GitHub 发布页' })).toBeVisible()
    const button = dialog.getByRole('button', { name: '在线更新并重启' })
    if (mode === 'busy' || mode === 'incoming') await expect(button).toBeDisabled()
    else await expect(button).toHaveCount(0)
  })
}

test('手动检查可区分网络失败和已是最新版本', async ({ page }) => {
  await desktopWindow(page, 'main', desktopState())
  await page.goto('/#/settings?section=components')
  await page.getByRole('button', { name: '检查更新' }).click()
  await expect(page.getByRole('dialog', { name: '已是最新版本' })).toBeVisible()
  await page.keyboard.press('Escape')
  await page.evaluate(async () => {
    const file = '/src/bridge.ts'
    const { bridge } = await import(/* @vite-ignore */ file)
    bridge.checkForUpdate = async () => { throw { code: 'NETWORK_FAILED', message: '访问 GitHub 失败' } }
  })
  await page.getByRole('button', { name: '检查更新' }).click()
  await expect(page.getByRole('dialog', { name: '检查更新失败' })).toContainText('访问 GitHub 失败')
})
