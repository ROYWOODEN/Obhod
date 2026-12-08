import { ref, watch } from 'vue'
import { invoke, isTauri } from '@tauri-apps/api/core'

export const locale = ref<'ru' | 'en'>(localStorage.getItem('obhod.locale') === 'en' ? 'en' : 'ru')

watch(
  locale,
  (language) => {
    localStorage.setItem('obhod.locale', language)
    document.documentElement.lang = language
    if (isTauri() && navigator.userAgent.includes('Windows')) {
      void invoke('set_tray_language', { english: language === 'en' }).catch(() => undefined)
    }
  },
  { immediate: true },
)

export function tr(ru: string, en: string) {
  return locale.value === 'en' ? en : ru
}

export function localizedError(value: string, area: 'update' | 'zapret' | 'app') {
  if (!value) return ''
  if (area === 'update') {
    if (/error sending request|timed out|failed to connect|dns|network|connection/i.test(value))
      return tr(
        'Не удалось связаться с GitHub. Проверьте подключение и попробуйте снова.',
        'Could not reach GitHub. Check your connection and try again.',
      )
    if (/signature|verification|signed version/i.test(value))
      return tr(
        'Не удалось проверить подпись обновления. Установка отменена.',
        'The update signature could not be verified. Installation was cancelled.',
      )
    if (/stop components/i.test(value))
      return tr(
        'Не удалось остановить компоненты перед обновлением.',
        'Could not stop the components before updating.',
      )
    if (/authentication|cancelled/i.test(value))
      return tr('Установка отменена в Windows.', 'Installation was cancelled in Windows.')
    return tr(
      'Обновление недоступно. Подробности в журнале Obhod.',
      'The update is unavailable. See the Obhod log for details.',
    )
  }
  if (area === 'zapret') {
    if (value === 'zapret_startup_approval_required')
      return tr(
        'Разрешите автозапуск zapret в разделе «Запуск и окно».',
        'Authorize zapret startup in Startup and window.',
      )
    if (value === 'zapret_startup_install_required')
      return tr(
        'Компонент автозапуска zapret отсутствует. Откройте «Запуск и окно» для восстановления.',
        'The zapret startup component is missing. Open Startup and window to repair it.',
      )
    if (value === 'zapret_startup_repair_failed')
      return tr(
        'Не удалось восстановить автозапуск. Запустите установщик Obhod.',
        'Could not repair startup. Run the Obhod installer.',
      )
    if (value === 'zapret_startup_account_required')
      return tr(
        'Для автозапуска zapret текущая учётная запись Windows должна быть администратором.',
        'Automatic zapret startup requires an administrator account in this Windows session.',
      )
    if (/Windows UAC.*1223/i.test(value))
      return tr('Запрос Windows отменён.', 'The Windows prompt was cancelled.')
    if (/winws exited|worker disconnected/i.test(value))
      return tr(
        'zapret неожиданно остановился. Проверьте драйвер WinDivert и журнал.',
        'zapret stopped unexpectedly. Check the WinDivert driver and logs.',
      )
    if (/WinDivert already registered/i.test(value))
      return tr(
        'WinDivert уже используется. Остановите другой сетевой фильтр и повторите запуск.',
        'WinDivert is already in use. Stop the other network filter and try again.',
      )
    if (/Windows UAC|not approved/i.test(value))
      return tr('Запуск требует подтверждения Windows.', 'Launching requires Windows approval.')
    if (/zapret is active/i.test(value))
      return tr('Сначала остановите zapret.', 'Stop zapret first.')
    if (/diagnostic_bad_input/i.test(value))
      return tr('Проверьте параметры диагностики.', 'Check your diagnostic settings.')
    if (/No supported|Missing bin|Unsupported/i.test(value))
      return tr(
        'Стратегия несовместима. Подробности в журнале.',
        'The strategy is incompatible. See the logs for details.',
      )
    return tr(
      'Не удалось выполнить действие zapret. Подробности в журнале.',
      'The zapret action failed. See the logs for details.',
    )
  }
  return tr(
    'Не удалось выполнить действие. Подробности в журнале Obhod.',
    'The action failed. See the Obhod log for details.',
  )
}
