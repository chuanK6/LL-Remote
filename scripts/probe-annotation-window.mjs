import { spawnSync } from 'node:child_process'
import { mkdirSync, writeFileSync } from 'node:fs'
import { resolve, join } from 'node:path'
import { toolchainEnv } from './toolchain.mjs'
const root = resolve(import.meta.dirname, '..')
const build = join(root, '.work', 'annotation-window-probe')
const qt = join(root, '.tools', 'Qt', '6.12.0', 'msvc2022_64')
const addon = join(root, 'third-party', 'moonlight-extension').replaceAll('\\', '/')
mkdirSync(build, { recursive: true })
const env = toolchainEnv()
env.PATH = `${join(qt, 'bin')};${join(root, 'engines', 'Moonlight')};${env.PATH}`
function run(command, args) {
  const result = spawnSync(command, args, { cwd: build, env, encoding: 'utf8', windowsHide: true })
  if (result.error) throw result.error
  if (result.status !== 0) throw new Error(result.stdout + result.stderr)
  return result.stdout
}
writeFileSync(join(build, 'probe.pro'), `QT += core gui network\nCONFIG += console c++17 release\nTEMPLATE = app\nTARGET = annotation-window-probe\nSOURCES += "${addon}/annotation-window-probe.cpp" "${addon}/llannotationmodel.cpp" "${addon}/llprivacyscreen.cpp"\nLIBS += user32.lib dwmapi.lib\nQMAKE_CXXFLAGS += /utf-8\n`)
run(join(qt, 'bin', 'qmake.exe'), ['probe.pro'])
run('nmake.exe', ['/NOLOGO'])
const output = run(join(build, 'release', 'annotation-window-probe.exe'), [])
writeFileSync(join(build, 'result.json'), output)
console.log(output.trim())
