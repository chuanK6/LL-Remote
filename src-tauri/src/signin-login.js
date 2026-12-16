async function login(credential) {
  const onLoginPage = () => window.top === window && location.origin === 'https://www.natpierce.cn' && location.pathname === '/pc/login/login.html'
  if (!onLoginPage()) return
  const finish = username => {
    if (!onLoginPage()) return
    sessionStorage.setItem('llremote-signin-account', username)
    location.replace('/pc/sign/index.html')
  }
  if (!window.llRemoteLoginWatching) {
    window.llRemoteLoginWatching = true
    sessionStorage.removeItem('llremote-signin-account')
    const watchLogin = attempts => {
      if (!onLoginPage()) return
      if (!window.jQuery?.fn?.ajaxSuccess) {
        if (attempts > 0) setTimeout(() => watchLogin(attempts - 1), 250)
        return
      }
      window.jQuery(document).ajaxSuccess((_, response, request) => {
        if (new URL(request.url, location.href).href !== location.origin + location.pathname || String(response.responseJSON?.code) !== '200') return
        const username = new URLSearchParams(request.data).get('username')
        if (username) finish(username)
      })
    }
    watchLogin(120)
  }
  if (!credential || window.llRemoteLoginStarted) return
  window.llRemoteLoginStarted = true
  const username = credential.username.trim().replace(/^\+86/, '')
  for (let attempt = 0; attempt < 120 && onLoginPage(); attempt++) {
    const form = document.querySelector('form.login')
    const user = form?.querySelector('#username')
    const password = form?.querySelector('#password')
    if (!(user instanceof HTMLInputElement) || !(password instanceof HTMLInputElement) ||
        password.type !== 'password' || user.disabled || password.disabled) {
      await new Promise(resolve => setTimeout(resolve, 250))
      continue
    }
    // Leave manual edits alone if the account lookup took longer than the page.
    if ((user.value && user.value !== username) || password.value) return
    const status = document.createElement('p')
    status.setAttribute('role', 'status')
    status.textContent = '正在使用 LL远程当前账号登录皎月连官网…'
    form.prepend(status)
    for (const [field, value] of [[user, username], [password, credential.password]]) {
      field.value = value
      field.dispatchEvent(new Event('input', { bubbles: true }))
      field.dispatchEvent(new Event('change', { bubbles: true }))
    }
    if (!onLoginPage() || !form.isConnected) continue
    const controller = new AbortController()
    const timer = setTimeout(() => controller.abort(), 15000)
    try {
      const response = await fetch('/pc/login/login.html', {
        method: 'POST',
        redirect: 'error',
        headers: { 'X-Requested-With': 'XMLHttpRequest' },
        signal: controller.signal,
        body: new URLSearchParams({ username, password: credential.password })
      })
      const result = response.ok ? await response.json() : null
      if (String(result?.code) === '200') {
        finish(credential.username)
        return
      }
    } catch {
      // A timeout is not evidence that the server rejected the request.
    } finally {
      clearTimeout(timer)
    }
    status.textContent = '自动登录未完成，请核对账号和密码后手动登录。'
    return
  }
}
