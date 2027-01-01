// Run only disposable, isolated app copies. Never copy a local Data folder or root config.
import { cp, mkdir, mkdtemp, readdir, readFile, writeFile, realpath, rm } from 'node:fs/promises'
import { basename, dirname, join, resolve } from 'node:path'
import { execFile } from 'node:child_process'
import { promisify } from 'node:util'
import { randomUUID } from 'node:crypto'

const workspace = resolve(import.meta.dirname, '..')
if (!process.argv[2]) throw new Error('Usage: node scripts/smoke-system-webview2.mjs <program directory> [--as-invoker]')
const source = resolve(process.argv[2])
const manifest = JSON.parse(await readFile(join(source, 'component-manifest.json'), 'utf8'))
const installed = manifest.portable === false
if (manifest.packaging.layoutVersion !== 2 || typeof manifest.portable !== 'boolean') throw new Error('Unsupported application layout')
const mode = installed ? 'installed' : 'portable'
const limited = process.argv.includes('--as-invoker')
const work = join(workspace, '.work')
await mkdir(work, { recursive: true })
if (await realpath(work) !== work) throw new Error('Workspace test directory must not be a link')
const temporary = await mkdtemp(join(work, 'WebView2 验证-'))
const application = join(temporary, '程序 目录')
const sourceExe = join(source, 'LLRemote.exe')
const originalExe = await readFile(sourceExe)

try {
  await mkdir(application)
  for (const entry of await readdir(source, { withFileTypes: true })) {
    if (!entry.isFile() || !/^(?:LLRemote\.EngineHost\.exe|[^\\]+\.dll|portable\.flag|component-manifest\.json)$/i.test(entry.name)) continue
    await cp(join(source, entry.name), join(application, entry.name))
  }
  for (const folder of ['engines', 'component-tools', 'licenses']) {
    await cp(join(source, folder), join(application, folder), {
      recursive: true,
      filter: async file => {
        const name = basename(file)
        if (/^(?:config|Data|credentials|cache|logs|WebView2|sunshine_state\.json|preferences\.json|devices\.json)$/i.test(name) ||
            /\.(?:pem|key|pfx|p12|log|ini|dpapi)$/i.test(name)) return false
        if (await realpath(file) !== file) throw new Error('Linked input is not safe for a launch fixture')
        return true
      },
    })
  }
  // Neither firewall rules nor physical/virtual display settings are part of this test.
  for (const helper of await readdir(join(application, 'component-tools'))) {
    if (/^Configure.*\.ps1$/i.test(helper)) await writeFile(join(application, 'component-tools', helper), 'exit 1\r\n')
  }
  const exe = Buffer.from(originalExe)
  const original = Buffer.from('cn.llremote.desktop')
  const identifier = Buffer.from('cn.llremote.t' + randomUUID().replaceAll('-', '').slice(0, 6))
  let count = 0
  for (let at = exe.indexOf(original); at !== -1; at = exe.indexOf(original, at + identifier.length)) {
    identifier.copy(exe, at)
    count++
  }
  if (!count) throw new Error('Cannot isolate the test instance')
  if (limited) {
    // Test-only copy as in smoke-wallpaper.mjs. The two distributions retain requireAdministrator.
    const level = Buffer.from('level="requireAdministrator"')
    const at = exe.indexOf(level)
    if (at < 0 || at !== exe.lastIndexOf(level)) throw new Error('Expected a unique administrator manifest')
    Buffer.from('level="asInvoker"'.padEnd(level.length, ' ')).copy(exe, at)
  }
  const target = join(application, 'LLRemote.exe')
  await writeFile(target, exe, { flag: 'wx' })
  const run = promisify(execFile)
  await run(process.execPath, [join(workspace, 'scripts/smoke-packaged.mjs'), target, '--fixture', '--isolated-instance', ...(installed ? ['--installed'] : [])],
    { cwd: workspace, windowsHide: true, timeout: 100000 })
  if (!(await readFile(sourceExe)).equals(originalExe)) throw new Error('Distribution changed during native test')
  const evidence = JSON.parse(await readFile(join(temporary, mode + '.json'), 'utf8'))
  Object.assign(evidence, { testCopy: true, asInvoker: limited, configurationHelpersDisabled: true, actualUserDataLoaded: false, originalExeUnchanged: true })
  const report = JSON.stringify(evidence, null, 2)
  await writeFile(join(work, 'webview2-' + evidence.version + '-' + mode + '-' + randomUUID() + '.json'), report + '\n', { flag: 'wx' })
  console.log(report)
} finally {
  const actual = await realpath(temporary)
  if (actual !== temporary || dirname(actual) !== work || !basename(actual).startsWith('WebView2 验证-')) throw new Error('Unsafe fixture path')
  await rm(actual, { recursive: true, maxRetries: 5, retryDelay: 300 })
}
