(() => {
  if (window.llRemoteSigninPending) return
  window.llRemoteSigninPending = true
  const submit = attempts => {
    if (location.origin !== 'https://www.natpierce.cn' || location.pathname !== '/pc/sign/index.html' || window.top !== window) return
    if (sessionStorage.getItem('llremote-signin-submitted')) return
    const button = document.querySelector('#qiandao')
    if (button instanceof HTMLElement && button.getClientRects().length &&
        !button.matches(':disabled, [aria-disabled="true"]') && getComputedStyle(button).visibility === 'visible') {
      sessionStorage.setItem('llremote-signin-submitted', '1')
      button.click()
      return
    }
    if (attempts > 0) setTimeout(() => submit(attempts - 1), 250)
  }
  submit(120)
})()
