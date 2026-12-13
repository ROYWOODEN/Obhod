import { invoke, isTauri } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import { computed, ref } from 'vue'
import { tr } from './i18n'

type Phase = 'stopped' | 'starting' | 'running' | 'stopping' | 'failed'
export type ProxyConnection = { server: string; port: number; secret: string; link: string }
export type ProxyPreferences = {
  port: number
  autoStart: boolean
  defaultDomains: boolean
  rotateSecret: boolean
}
type LogEntry = { id: number; time: number; event: string; detail: string | null }
type Snapshot = Omit<ProxyPreferences, 'rotateSecret'> & {
  revision: number
  phase: Phase
  failure: string | null
  version: string | null
  logs: LogEntry[]
}

export const proxyDesktop = isTauri()
export const proxy = ref<Snapshot>()
export const proxyPending = ref(false)
const actionError = ref('')
export const proxyError = computed(() => actionError.value || proxy.value?.failure)
export const proxyActive = computed(() =>
  ['starting', 'running', 'stopping'].includes(proxy.value?.phase ?? ''),
)
export const proxyStatus = computed(() => {
  const names = {
    stopped: tr('Остановлен', 'Stopped'),
    starting: tr('Запускается', 'Starting'),
    running: tr('Работает', 'Running'),
    stopping: tr('Останавливается', 'Stopping'),
    failed: tr('Ошибка', 'Error'),
  }
  if (!proxyDesktop) return tr('Откройте в приложении', 'Open in the desktop app')
  return proxy.value ? names[proxy.value.phase] : tr('Статус недоступен', 'Status unavailable')
})

function apply(snapshot: Snapshot) {
  if (!proxy.value || snapshot.revision >= proxy.value.revision) proxy.value = snapshot
}

export async function subscribeProxy() {
  if (!proxyDesktop) return () => undefined
  try {
    const dispose = await listen<Snapshot>('telegram-proxy:changed', ({ payload }) =>
      apply(payload),
    )
    try {
      apply(await invoke<Snapshot>('proxy_snapshot'))
    } catch {
      actionError.value = 'ipc_failed'
    }
    return dispose
  } catch {
    actionError.value = 'ipc_failed'
    return () => undefined
  }
}

export async function proxyAction(
  action: 'start' | 'stop' | 'restart' | 'configure' | 'rotate_secret',
  preferences?: ProxyPreferences,
) {
  if (!proxyDesktop || proxyPending.value) return false
  proxyPending.value = true
  try {
    await proxyRequest<Snapshot>('proxy_' + action, preferences ? { preferences } : undefined).then(
      apply,
    )
    return true
  } catch {
    return false
  } finally {
    proxyPending.value = false
  }
}

export async function proxyRequest<T>(command: string, args?: Record<string, unknown>) {
  actionError.value = ''
  try {
    return await invoke<T>(command, args)
  } catch (error) {
    actionError.value = typeof error === 'string' ? error : 'ipc_failed'
    throw error
  }
}

export function proxyMessage(code: string) {
  const messages: Record<string, string> = {
    starting: tr('Запуск прокси', 'Starting proxy'),
    stopping: tr('Остановка прокси', 'Stopping proxy'),
    stopped: tr('Прокси остановлен', 'Proxy stopped'),
    running: tr('Прокси принимает локальные подключения', 'Proxy is accepting local connections'),
    secret_rotated: tr('Ключ прокси обновлён', 'Proxy key updated'),
    settings_saved: tr('Настройки прокси сохранены', 'Proxy preferences saved'),
    port_in_use: tr(
      'Порт занят другим процессом. Выберите другой порт.',
      'The port is in use. Choose a different port.',
    ),
    port_unavailable: tr(
      'Windows не разрешила открыть этот порт. Попробуйте другой.',
      'Windows could not bind this port. Try a different one.',
    ),
    invalid_port: tr('Укажите порт от 1 до 65535.', 'Enter a port from 1 to 65535.'),
    sidecar_missing: tr(
      'Файл tg-ws-proxy.exe отсутствует рядом с Obhod.',
      'tg-ws-proxy.exe is missing from the Obhod directory.',
    ),
    spawn_failed: tr(
      'Windows не смогла запустить процесс прокси под управлением Obhod.',
      'Windows could not start the managed proxy process.',
    ),
    process_exited: tr(
      'Процесс прокси завершился. Подробности в журналах.',
      'The proxy process exited. See the logs for details.',
    ),
    process_unavailable: tr(
      'Не удалось получить состояние процесса.',
      'The process status could not be determined.',
    ),
    startup_timeout: tr(
      'Прокси не открыл порт за отведённое время.',
      'The proxy did not open its port in time.',
    ),
    stop_failed: tr(
      'Не удалось остановить процесс прокси.',
      'The proxy process could not be stopped.',
    ),
    update_installing: tr('Идёт установка обновления.', 'An update is being installed.'),
    proxy_busy: tr(
      'Дождитесь завершения текущего действия.',
      'Wait for the current operation to finish.',
    ),
    stop_to_save: tr(
      'Остановите прокси перед изменением подключения.',
      'Stop the proxy before changing its connection settings.',
    ),
    settings_unavailable: tr(
      'Настройки прокси недоступны. Попробуйте сохранить их снова.',
      'Proxy preferences are unavailable. Try saving them again.',
    ),
    settings_invalid: tr(
      'Файл настроек повреждён. Сохраните настройки заново.',
      'The preferences file is invalid. Save the settings again.',
    ),
    settings_save_failed: tr(
      'Не удалось сохранить настройки в профиле Windows.',
      'Preferences could not be saved in the Windows profile.',
    ),
    secret_unavailable: tr(
      'Не удалось создать ключ прокси.',
      'The proxy key could not be generated.',
    ),
    telegram_open_failed: tr(
      'Не удалось открыть Telegram. Скопируйте ссылку вручную.',
      'Could not open Telegram. Copy the link manually.',
    ),
  }
  return (
    messages[code] ??
    tr('Не удалось связаться с управлением прокси.', 'The proxy controls could not be reached.')
  )
}
