import { spawnSync } from 'node:child_process'
import { mkdirSync, writeFileSync } from 'node:fs'
import { resolve, join } from 'node:path'
import { toolchainEnv } from './toolchain.mjs'

const root = resolve(import.meta.dirname, '..')
const build = join(root, '.work', 'annotation-tests')
const qt = join(root, '.tools', 'Qt', '6.12.0', 'msvc2022_64')
const addon = join(root, 'third-party', 'moonlight-extension').replaceAll('\\', '/')
const source = join(root, 'third-party', 'sources', 'moonlight').replaceAll('\\', '/')
const dependency = join(root, 'third-party', 'sources', 'moonlight', 'libs', 'windows').replaceAll('\\', '/')
mkdirSync(build, { recursive: true })
const env = toolchainEnv()
env.QT_QPA_PLATFORM = 'offscreen'
env.QT_QPA_PLATFORM_PLUGIN_PATH = join(qt, 'plugins', 'platforms')
env.PATH = `${join(qt, 'bin')};${join(root, 'engines', 'Moonlight')};${env.PATH}`
function run(command, args) {
  const result = spawnSync(command, args, { cwd: build, env, encoding: 'utf8', windowsHide: true })
  if (result.error) throw result.error
  if (result.status !== 0) throw new Error(`Annotation test exit ${result.status}:\n` + result.stdout + result.stderr)
  return result.stdout
}
run('python.exe', [join(root, 'third-party/moonlight-extension/apply.py')])
writeFileSync(join(build, 'annotation-test.pro'), `QT += core gui network qml widgets\nCONFIG += console c++17 release\nCONFIG -= app_bundle\nTEMPLATE = app\nTARGET = annotation-test\nSOURCES += "${addon}/annotation-test.cpp" "${source}/app/llremote/llannotationmodel.cpp" "${source}/app/backend/nvaddress.cpp"\nINCLUDEPATH += "${source}" "${source}/app" "${source}/moonlight-common-c/moonlight-common-c/src" "${dependency}/include" "${dependency}/include/x64" "${dependency}/include/x64/SDL2"\nLIBS += "${dependency}/lib/x64/libcrypto.lib" "${dependency}/lib/x64/SDL2.lib" user32.lib ole32.lib\nQMAKE_CXXFLAGS += /utf-8\n`)
run(join(qt, 'bin', 'qmake.exe'), ['annotation-test.pro'])
run('nmake.exe', ['/NOLOGO'])
const helper = process.argv[2] ? [resolve(process.argv[2])] : []
console.log(run(join(build, 'release', 'annotation-test.exe'), helper).trim())
