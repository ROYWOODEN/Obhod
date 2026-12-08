import { isTauri } from '@tauri-apps/api/core'
import { createApp } from 'vue'
import App from './App.vue'
import './style.css'

if (isTauri()) {
  // The WebView2 setting takes effect on navigation. Cover the initial document too.
  window.addEventListener(
    'keydown',
    (event) => {
      if (event.key === 'F5' || (event.ctrlKey && event.code === 'KeyR')) event.preventDefault()
    },
    { capture: true },
  )
}
createApp(App).mount('#app')
