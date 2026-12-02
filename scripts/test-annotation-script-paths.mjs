// Exercise the actual PowerShell -File entry point with Tauri-style paths.
// NetSecurity operations are read-only (-Action plan); no helper is launched.
import { execFile } from 'node:child_process'
import { promisify } from 'node:util'
import { copyFile, mkdir, mkdtemp, readFile, rm, writeFile } from 'node:fs/promises'
import path from 'node:path'
import { fileURLToPath } from 'node:url'
import assert from 'node:assert/strict'

const run = promisify(execFile)
const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..')
const work = path.join(root, '.work')
await mkdir(work, { recursive: true })
const temporary = await mkdtemp(path.join(work, 'annotation-path-test-'))
const scriptRoot = path.join(temporary, '中文 空格', 'component-tools')
const dataRoot = path.join(temporary, '中文 数据')
const script = path.join(scriptRoot, 'ConfigureAnnotation.ps1')
const program = path.join(temporary, '中文 空格', 'Moonlight.exe')
const stateFile = path.join(dataRoot, 'annotation-firewall.json')
const options = { cwd: root, windowsHide: true, timeout: 30000, encoding: 'utf8' }
try {
  await mkdir(scriptRoot, { recursive: true })
  await mkdir(dataRoot, { recursive: true })
  await copyFile(path.join(root, 'component-tools/ConfigureAnnotation.ps1'), script)
  await copyFile(path.join(root, 'component-tools/AnnotationFirewallRules.ps1'), path.join(scriptRoot, 'AnnotationFirewallRules.ps1'))
  await writeFile(program, 'Mock path validation input; never executed.')
  const { stdout: addressOutput } = await run('powershell.exe', ['-NoProfile', '-NonInteractive', '-Command', "Get-NetIPAddress -AddressState Preferred -AddressFamily IPv4 | Where-Object { $_.IPAddress -ne '127.0.0.1' } | Select-Object -First 1 -ExpandProperty IPAddress"], options)
  const address = addressOutput.trim()
  assert.match(address, /^\d+\.\d+\.\d+\.\d+$/)
  for (const extended of [false, true]) {
    const prefix = extended ? '\\\\?\\' : ''
    const { stdout, stderr } = await run('powershell.exe', [
      '-NoProfile', '-NonInteractive', '-ExecutionPolicy', 'Bypass', '-File', prefix + script,
      '-Action', 'plan', '-Program', prefix + program, '-StateFile', prefix + stateFile,
      '-Port', '48020', '-LocalAddress', address,
    ], options)
    const report = JSON.parse(stdout)
    assert.equal(report.ok, true)
    assert.equal(report.dryRun, true)
    assert.equal(stderr, '')
    await assert.rejects(readFile(stateFile), { code: 'ENOENT' })
    console.log(JSON.stringify({ ok: true, extended, spacesAndChinese: true, actualFileEntryPoint: true, realFirewallMutations: 0 }))
  }
} finally {
  // Only our unique temporary directory; verify containment before cleanup.
  const relative = path.relative(work, temporary)
  assert.ok(relative && !relative.startsWith('..') && !path.isAbsolute(relative))
  await rm(temporary, { recursive: true, force: true })
}
