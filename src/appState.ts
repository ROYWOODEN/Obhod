import { reactive } from 'vue'
import { invoke, isTauri } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import { version } from '../package.json'
import { tr } from './i18n'

export type Theme = 'system' | 'light' | 'dark'
type LogEvent = 'strategy'
type LogEntry = { id: number; time: number; source: string; event: LogEvent; detail: string }

export const availableUpdate = reactive({
  version: '',
  notes: '',
  checked: false,
  busy: false,
  checking: false,
  noRelease: false,
  error: '',
  downloaded: 0,
  total: 0,
})
export async function checkForUpdate(install = false) {
  if (!isTauri() || availableUpdate.busy) return
  availableUpdate.busy = true
  availableUpdate.checking = !install
  availableUpdate.error = ''
  availableUpdate.noRelease = false
  try {
    if (install) {
      availableUpdate.downloaded = 0
      await invoke('update_install')
    } else {
      const release = await invoke<{ version: string; notes: string } | null>('update_check')
      availableUpdate.version = release?.version ?? ''
      availableUpdate.notes = release?.notes ?? ''
      availableUpdate.checked = true
    }
  } catch (e) {
    const message = String(e)
    availableUpdate.noRelease = !install && /valid release JSON|404 Not Found/i.test(message)
    if (!availableUpdate.noRelease) availableUpdate.error = message
    availableUpdate.checked = false
    availableUpdate.version = ''
  } finally {
    availableUpdate.checking = false
    availableUpdate.busy = false
  }
}
export async function initializeUpdates() {
  if (!isTauri()) return
  await listen<[number, number | null]>('update-progress', ({ payload: [bytes, total] }) => {
    availableUpdate.downloaded = bytes
    availableUpdate.total = total ?? 0
  })
  if (import.meta.env.PROD) void checkForUpdate()
}
export const currentAppVersion = version
export const activity = reactive<LogEntry[]>([])

let nextLog = 1
export function addLog(event: LogEvent, detail: string) {
  activity.unshift({
    id: nextLog++,
    time: Date.now(),
    source: 'zapret',
    event,
    detail,
  })
}

export function logText(event: LogEvent, detail: string) {
  const descriptions = {
    strategy: tr('Выбрана стратегия', 'Strategy selected'),
  }
  return `${descriptions[event]} · ${detail}`
}
