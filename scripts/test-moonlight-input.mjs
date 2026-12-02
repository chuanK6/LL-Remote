import { spawnSync } from 'node:child_process'
import { mkdirSync } from 'node:fs'
import { resolve, join } from 'node:path'
import { toolchainEnv } from './toolchain.mjs'

const root = resolve(import.meta.dirname, '..')
const build = join(root, '.work', 'moonlight-input-tests')
mkdirSync(build, { recursive: true })
const env = toolchainEnv()
function run(command, args) {
  const result = spawnSync(command, args, { cwd: build, env, encoding: 'utf8', windowsHide: true })
  if (result.error) throw result.error
  if (result.status !== 0) throw new Error(result.stdout + result.stderr)
}
run('cl.exe', ['/nologo', '/std:c++17', '/EHsc', '/W4', join(root, 'third-party', 'moonlight-extension', 'inputgate-test.cpp'), '/Fe:inputgate-test.exe'])
run(join(build, 'inputgate-test.exe'), [])
console.log('Moonlight input gate: normal/viewing/resume and concurrent timer senders passed.')
