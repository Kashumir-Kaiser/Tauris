// Read only the cached appearance before first paint. SQLite owns the preference.
;(function () {
  let mode
  try {
    mode = localStorage.getItem('tauris-theme')
  } catch {
    // Storage may be disabled in a private browser.
  }
  const dark = mode === 'dark' || (mode !== 'light' && matchMedia('(prefers-color-scheme: dark)').matches)
  document.documentElement.dataset.theme = dark ? 'dark' : 'light'
  document.querySelector('meta[name="color-scheme"]').content = dark ? 'dark light' : 'light dark'
})()
