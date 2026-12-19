import { reactive } from 'vue'
import { Channel, invoke, isTauri } from '@tauri-apps/api/core'
import { version } from '../package.json'
import { tr } from './i18n'

export type Theme = 'system' | 'light' | 'dark'
type LogEvent = 'strategy'
type LogEntry = { id: number; time: number; source: string; event: LogEvent; detail: string }
type UpdatePhase = 'idle' | 'downloading' | 'installing' | 'failed' | 'complete'
type UpdateProgress =
  { phase: 'downloading'; downloaded: number; total: number | null } | { phase: 'installing' }

const updateTargetKey = 'obhod.updateTarget'
export const availableUpdate = reactive({
  version: '',
  notes: '',
  checked: false,
  checking: false,
  noRelease: false,
  error: '',
})
export const updateInstallation = reactive({
  phase: 'idle' as UpdatePhase,
  version: '',
  error: '',
  canRestore: false,
  restoring: false,
  restoreError: '',
  downloaded: 0,
  total: null as number | null,
})
export async function checkForUpdate() {
  if (!isTauri() || availableUpdate.checking || updateInstallation.phase !== 'idle') return
  availableUpdate.checking = true
  availableUpdate.error = ''
  availableUpdate.noRelease = false
  try {
    const release = await invoke<{ version: string; notes: string } | null>('update_check')
    availableUpdate.version = release?.version ?? ''
    availableUpdate.notes = release?.notes ?? ''
    availableUpdate.checked = true
  } catch (e) {
    const message = String(e)
    availableUpdate.noRelease = /valid release JSON|404 Not Found/i.test(message)
    if (!availableUpdate.noRelease) availableUpdate.error = message
    availableUpdate.checked = false
    availableUpdate.version = ''
  } finally {
    availableUpdate.checking = false
  }
}
export async function installUpdate() {
  const { phase } = updateInstallation
  if (
    !isTauri() ||
    !availableUpdate.version ||
    availableUpdate.checking ||
    (phase !== 'idle' && phase !== 'failed')
  )
    return

  Object.assign(updateInstallation, {
    phase: 'downloading',
    version: availableUpdate.version,
    error: '',
    restoreError: '',
    downloaded: 0,
    total: null,
  })
  let receivingProgress = true
  try {
    localStorage.setItem(updateTargetKey, updateInstallation.version)
    const progress = new Channel<UpdateProgress>((event) => {
      if (!receivingProgress) return
      if (event.phase === 'downloading') {
        updateInstallation.downloaded = event.downloaded
        updateInstallation.total = event.total
      } else {
        updateInstallation.phase = 'installing'
      }
    })
    await invoke('update_install', { progress })
  } catch (e) {
    receivingProgress = false
    localStorage.removeItem(updateTargetKey)
    updateInstallation.error = String(e)
    updateInstallation.canRestore = await invoke<boolean>('update_can_restore').catch(() => false)
    updateInstallation.phase = 'failed'
  }
}
export async function restoreComponents() {
  if (updateInstallation.restoring) return
  updateInstallation.restoring = true
  updateInstallation.restoreError = ''
  try {
    await invoke('update_restore')
    updateInstallation.canRestore = false
    updateInstallation.phase = 'idle'
  } catch (e) {
    updateInstallation.restoreError = String(e)
  } finally {
    updateInstallation.restoring = false
  }
}
export function dismissUpdateDialog() {
  if (updateInstallation.restoring) return
  const { phase } = updateInstallation
  if (phase !== 'failed' && phase !== 'complete') return
  if (phase === 'failed' && updateInstallation.canRestore)
    void invoke('update_discard_restore').catch(() => undefined)
  updateInstallation.phase = 'idle'
  if (phase === 'complete' && import.meta.env.PROD) void checkForUpdate()
}
export function initializeUpdates() {
  if (!isTauri()) return
  const target = localStorage.getItem(updateTargetKey)
  localStorage.removeItem(updateTargetKey)
  if (target === currentAppVersion) {
    updateInstallation.version = currentAppVersion
    updateInstallation.phase = 'complete'
  } else if (import.meta.env.PROD) {
    void checkForUpdate()
  }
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
