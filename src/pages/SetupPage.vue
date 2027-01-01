<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { bridge, native } from '../bridge'
import { maskAccount } from '../domain'
import { useAppStore } from '../stores/app'
import PageHeading from '../components/PageHeading.vue'
import { Check, ArrowRight, LockKeyhole } from 'lucide-vue-next'
import PasswordField from '../components/PasswordField.vue'
import SegmentedControl from '../components/SegmentedControl.vue'
import FeedbackMessage from '../components/FeedbackMessage.vue'
const app = useAppStore()
const route = useRoute()
const router = useRouter()
const login = computed(() => route.name === 'login')
const returnToDirect = computed(() => !login.value && route.query.from === 'direct')
const mode = ref(app.snapshot.sunshine.accountInitialized ? 'existing' : 'create')
const modes = computed(() => [
  { id: 'create', label: '创建管理账号' },
  { id: 'existing', label: '使用已有账号' },
  ...(app.snapshot.sunshine.credentialValid ? [{ id: 'change', label: '修改管理账号' }] : []),
])
const steps = computed(() => [
  { label: 'Sunshine 管理账号', complete: app.snapshot.preferences.setupComplete, current: !login.value },
  { label: '皎月连登录', complete: app.snapshot.account.authenticated, current: login.value },
  { label: '设备连接', complete: !app.needsOnboarding, current: false },
])
const savedUsername = login.value ? app.snapshot.account.username : app.snapshot.preferences.sunshineUsername
const username = ref(savedUsername || (login.value ? '' : 'sunshine'))
const editingUsername = ref(!savedUsername)
async function changeUsername() {
  editingUsername.value = !editingUsername.value
  username.value = editingUsername.value ? '' : savedUsername || ''
  password.value = ''
  confirm.value = ''
  await nextTick()
  document.getElementById('setupUser')?.focus()
}
const reusingLogin = computed(() => login.value && app.snapshot.account.authenticated && username.value.trim() === app.snapshot.account.username)
const password = ref('')
const confirm = ref('')
const remember = ref(app.snapshot.preferences.rememberLogin)
const acceptAfterLogin = ref(app.snapshot.preferences.alwaysAcceptControl)
const initialAcceptAfterLogin = acceptAfterLogin.value
const connectionPassword = ref('')
const webPassword = ref('')
const validation = ref('')
const localAuthorization = ref(false)
const localPassword = ref('')
const invalid = ref('')
watch([mode, username, password, confirm], () => { validation.value = ''; invalid.value = '' })
function report(field: string, message: string) {
  invalid.value = field
  validation.value = message
  document.getElementById(field)?.focus()
}
watch(localAuthorization, async needed => {
  if (needed) { await nextTick(); document.getElementById('natWebPassword')?.focus() }
})
let active = true
let passwordsLoading = false, lastConnectionPassword = '', lastWebPassword = ''
async function readPasswords() {
  if (!native || !login.value || passwordsLoading) return
  passwordsLoading = true
  try {
    const value = await bridge.localServerPasswords()
    if (!active) return
    if (!connectionPassword.value || connectionPassword.value === lastConnectionPassword) connectionPassword.value = value.connectionPassword
    if (!webPassword.value || webPassword.value === lastWebPassword) webPassword.value = value.webPassword
    lastConnectionPassword = value.connectionPassword; lastWebPassword = value.webPassword
  } catch {} finally { passwordsLoading = false }
}
onMounted(readPasswords)
watch(() => app.snapshot.account.updatedAt, readPasswords)
watch(() => app.snapshot.sunshine.accountInitialized, initialized => { if (!login.value && initialized && mode.value === 'create') mode.value = 'existing' })
async function continueLogin() {
  await app.refresh()
  if (active && app.snapshot.preferences.setupComplete) await router.push(returnToDirect.value ? '/direct' : app.onboardingPath)
}
async function submit() {
  validation.value = ''
  if (!username.value.trim()) return report('setupUser', '请输入用户名。')
  if (!reusingLogin.value && !password.value) return report('setupPassword', '请输入密码。')
  if (!login.value && mode.value !== 'existing' && password.value !== confirm.value) return report('setupConfirm', '两次输入的密码不一致。')
  const result = await app.run(() => login.value ? reusingLogin.value ? bridge.refresh() : bridge.login(username.value.trim(), password.value, remember.value) : bridge.sunshineAccount(username.value.trim(), password.value, confirm.value, mode.value))
  if (!active) return
  if (!result) {
    if (app.error?.code === 'LOCAL_AUTHORIZATION_REQUIRED') localAuthorization.value = true
    if (!login.value && app.error?.code === 'SUNSHINE_ACCOUNT_REQUIRED') {
      if (app.error.message.includes('已检测到')) mode.value = 'existing'
      if (app.error.message.includes('尚未设置')) mode.value = 'create'
    }
    return
  }
  password.value = ''; confirm.value = ''; app.apply(result)
  if (login.value && acceptAfterLogin.value && !result.account.serverRunning) {
    const accepted = await app.run(() => bridge.acceptControl(true, connectionPassword.value, webPassword.value))
    if (!active) return
    if (accepted) { app.apply(accepted); connectionPassword.value = ''; webPassword.value = '' }
    else return
  }
  if (login.value && (acceptAfterLogin.value !== initialAcceptAfterLogin || remember.value !== app.snapshot.preferences.rememberLogin)) {
    const saved = await app.run(() => bridge.savePreferences({ alwaysAcceptControl: acceptAfterLogin.value, rememberLogin: remember.value }))
    if (!active || !saved) return
    app.apply(saved)
  }
  await router.push(returnToDirect.value ? '/direct' : result.account.authenticated ? '/assist' : '/login')
}
async function authorize() {
  const result = await app.run(() => bridge.authorize(localPassword.value))
  localPassword.value = ''
  if (result) { app.apply(result); localAuthorization.value = false }
}
onBeforeUnmount(() => { active = false; password.value = ''; confirm.value = ''; localPassword.value = ''; connectionPassword.value = ''; webPassword.value = '' })
</script>
<template>
  <div class="setup-page">
    <ol class="setup-stepper" aria-label="首次连接步骤">
      <li v-for="(step, i) in steps" :key="step.label" :class="{ complete: step.complete }"
        :aria-current="step.current ? 'step' : undefined">
        <span><Check v-if="step.complete" :size="14" aria-label="已完成" /><template v-else>{{ i + 1 }}</template></span>
        {{ step.label }}
      </li>
    </ol>
    <section class="panel setup-main">
      <PageHeading
        :title="login ? '登录皎月连' : app.snapshot.preferences.setupComplete ? 'Sunshine 管理账号' : '首次使用 · 设置 Sunshine 账号'"
        :description="login ? '登录后可以查看同账号在线设备，或使用访问码连接。' : '用于管理本机的远程服务和确认首次配对请求。'" />
      <FeedbackMessage v-if="!login && app.snapshot.preferences.setupComplete" message="Sunshine 管理账号已设置。验证账号后可在 LL 内确认 PIN 或修改采集设置。" kind="success" />
      <button v-if="!login && app.snapshot.preferences.setupComplete" type="button" class="secondary continue" :disabled="app.loading" @click="continueLogin">
        {{ returnToDirect ? '返回 IP 直连' : app.snapshot.account.authenticated ? '开始协助' : '继续登录皎月连' }}<ArrowRight :size="16" />
      </button>
      <FeedbackMessage v-if="login && app.snapshot.preferences.setupComplete" message="前一步已完成，已同步 Sunshine 账号状态。" kind="success" />
      <div v-if="login && !app.snapshot.preferences.setupComplete" class="inline-confirm">
        <span>Sunshine 管理账号尚未设置。</span>
        <button type="button" class="tiny-button" @click="router.push('/setup')">设置 Sunshine 管理账号</button>
      </div>
      <FeedbackMessage v-if="!login && app.snapshot.sunshine.external && !app.snapshot.sunshine.running" message="Sunshine 服务尚未启动。保存或验证账号时，LL远程会请求 Windows 授权并启动服务。" />
      <SegmentedControl v-if="!login" v-model="mode" label="管理账号操作" :options="modes" />

      <form class="setup-form" @submit.prevent="submit">
        <label class="form-label" for="setupUser">{{ login ? '皎月连账号' : '用户名' }}</label>
        <div class="username-row">
          <input v-if="editingUsername" id="setupUser" v-model="username" class="text-input" required autocomplete="username" maxlength="128"
            :aria-invalid="invalid === 'setupUser'" :aria-describedby="invalid === 'setupUser' ? 'setupError' : undefined" />
          <input v-else id="setupUser" class="text-input" readonly :value="maskAccount(username)" autocomplete="off" />
          <button v-if="savedUsername" class="tiny-button" type="button" :disabled="app.loading" @click="changeUsername">
            {{ editingUsername ? '取消更换' : '更换账号' }}
          </button>
        </div>
        <label class="form-label" for="setupPassword">{{ mode === 'change' && !login ? '新密码' : '密码' }}</label>
        <PasswordField id="setupPassword" v-model="password" label="密码" :required="!reusingLogin"
          :autocomplete="login || mode === 'existing' ? 'current-password' : 'new-password'" maxlength="1024"
          :placeholder="reusingLogin ? '已登录，将复用现有登录状态' : ''" :aria-invalid="invalid === 'setupPassword'" />
        <template v-if="!login && mode !== 'existing'">
          <label class="form-label" for="setupConfirm">确认密码</label>
          <PasswordField id="setupConfirm" v-model="confirm" label="确认密码" required autocomplete="new-password"
            maxlength="1024" :aria-invalid="invalid === 'setupConfirm'" :aria-describedby="invalid === 'setupConfirm' ? 'setupError' : undefined" />
        </template>

        <template v-if="login">
          <label class="checkbox-row"><input v-model="remember" type="checkbox" />在本机记住登录</label>
          <fieldset class="role-choice">
            <legend>本机用途</legend>
            <label class="radio-row"><input v-model="acceptAfterLogin" type="radio" name="role" :value="false" />仅控制其他电脑</label>
            <label class="radio-row"><input v-model="acceptAfterLogin" type="radio" name="role" :value="true" />本机也接受控制</label>
          </fieldset>
          <template v-if="acceptAfterLogin && !app.snapshot.account.serverRunning">
            <label class="form-label" for="localConnectionPassword">本机连接密码</label>
            <PasswordField id="localConnectionPassword" v-model="connectionPassword" label="本机连接密码" placeholder="已有有效配置时可留空" autocomplete="new-password" />
            <label class="form-label" for="setupWebPassword">组网页面访问密码（可选）</label>
            <PasswordField id="setupWebPassword" v-model="webPassword" label="页面访问密码" autocomplete="new-password"
              minlength="6" maxlength="20" placeholder="留空时使用已有页面密码或本机连接密码" />
            <p class="form-note">页面访问密码需要 6–20 位。本机连接密码较长时，请单独设置页面密码。</p>
          </template>
        </template>
        <p class="form-note password-help">
          <LockKeyhole :size="14" aria-hidden="true" />{{ login ? '登录凭据由当前 Windows 用户加密保存。' : '管理密码仅供本机使用。皎月连密码、连接密码和配对 PIN 需分别填写。' }}
        </p>
        <FeedbackMessage id="setupError" :message="validation" kind="error" />
        <div class="page-actions start">
          <button class="primary" type="submit" :disabled="app.loading || (login && !app.snapshot.preferences.setupComplete)">
            <span v-if="app.loading" class="spinner" />
            {{ app.loading ? '正在验证…' : login ? '登录并继续' : mode === 'existing' ? '验证并继续' : '保存并继续' }}
            <ArrowRight v-if="!app.loading" :size="16" />
          </button>
          <button type="button" class="tiny-button" @click="router.push('/diagnostics')">连接诊断</button>
        </div>
      </form>
      <form v-if="localAuthorization" class="setup-form authorization" @submit.prevent="authorize">
        <FeedbackMessage message="皎月连的本地管理接口设有访问密码，请验证后继续。" kind="warning" />
        <label class="form-label" for="natWebPassword">本地管理访问密码</label>
        <PasswordField id="natWebPassword" v-model="localPassword" label="本地管理访问密码" autocomplete="current-password" />
        <div class="page-actions start"><button class="secondary" type="submit" :disabled="app.loading">验证访问密码</button></div>
      </form>
    </section>
  </div>
</template>

<style scoped>
.setup-page { max-width: 610px; margin: 0 auto; }
.setup-main { padding: clamp(20px, 4cqw, 34px); }
.setup-main :deep(.page-title) { font-size: 22px; }
.setup-stepper { display: flex; align-items: center; justify-content: space-between; padding: 0; list-style: none; margin: 0 0 22px; }
.setup-stepper li { display: flex; gap: 8px; align-items: center; color: var(--muted); font-size: var(--small); }
.setup-stepper li:not(:last-child) { flex: 1; }
.setup-stepper li:not(:last-child)::after { content: ""; height: 1px; flex: 1; margin: 0 16px 0 8px; background: var(--control-border); }
.setup-stepper span {
  display: grid; place-items: center; flex: none; width: 24px; height: 24px; background: var(--hover);
  border: 1px solid var(--control-border); border-radius: 50%; font-weight: var(--strong);
}
.setup-stepper .complete span { color: var(--positive); background: var(--positive-soft); border-color: transparent; }
.setup-stepper li[aria-current] { color: var(--accent); font-weight: var(--strong); }
.setup-stepper li[aria-current] span { color: white; background: var(--accent); border-color: transparent; }
.continue { margin-bottom: 16px; }
.setup-form .primary { flex: 1; min-height: var(--control-lg); }
.username-row { display: flex; align-items: center; gap: 8px; }
.username-row .text-input { min-width: 0; flex: 1; }
.setup-form .checkbox-row { margin-block: 8px; }
.role-choice { display: flex; gap: 4px 20px; flex-wrap: wrap; margin: 0; padding: 0; border: none; min-width: 0; }
.role-choice legend { font-size: var(--small); color: var(--muted); padding: 0; }
.password-help { display: flex; align-items: flex-start; gap: 7px; }
.password-help svg { margin-top: 3px; }
.authorization { border-top: 1px solid var(--line); padding-top: 18px; margin-top: 20px; }
@container content (max-width: 470px) {
  .setup-stepper li { font-size: var(--caption); }
  .setup-stepper li:not(:last-child)::after { margin: 0 6px; }
}
</style>
