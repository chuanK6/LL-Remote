import { spawnSync } from 'node:child_process'
import { mkdirSync, writeFileSync } from 'node:fs'
import { resolve, join } from 'node:path'
import { toolchainEnv } from './toolchain.mjs'
const root=resolve(import.meta.dirname,'..')
const build=join(root,'.work','annotation-tests','screens')
const addon=join(root,'third-party','moonlight-extension').replaceAll('\\','/')
const qt=join(root,'.tools','Qt','6.12.0','msvc2022_64')
mkdirSync(build,{recursive:true})
const env=toolchainEnv()
env.PATH=`${join(qt,'bin')};${join(root,'engines','Moonlight')};${env.PATH}`
env.QT_QPA_PLATFORM='windows'
function run(command,args) {
    const result=spawnSync(command,args,{cwd:build,env,encoding:'utf8',windowsHide:true})
    if(result.error)throw result.error
    if(result.status!==0)throw new Error(result.stdout+result.stderr)
    return result.stdout
}
writeFileSync(join(build,'annotation-screen-test.pro'),`QT += core gui network\nCONFIG += console c++17 release\nCONFIG -= app_bundle\nTEMPLATE = app\nTARGET = annotation-screen-test\nSOURCES += "${addon}/annotation-screen-test.cpp" "${addon}/llannotationhost.cpp" "${addon}/llannotationmodel.cpp" "${addon}/llprivacyscreen.cpp"\nINCLUDEPATH += "${addon}"\nLIBS += user32.lib\nQMAKE_CXXFLAGS += /utf-8\n`)
run(join(qt,'bin','qmake.exe'),['annotation-screen-test.pro'])
run('nmake.exe',['/NOLOGO'])
console.log(run(join(build,'release','annotation-screen-test.exe'),[]).trim())
