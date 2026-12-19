<script setup lang="ts">
import { computed, onMounted, ref } from 'vue'
import { invoke } from '@tauri-apps/api/core'
import {
  autoEngine,
  changeAutoStart,
  savingSelection,
  desktop,
  engineError,
  ready,
} from '../engine'
import AppIcon from './AppIcon.vue'
import {
  checkForUpdate,
  availableUpdate,
  currentAppVersion,
  installUpdate,
  updateInstallation,
  type Theme,
} from '../appState'
import { localizedError, locale, tr } from '../i18n'

const launch = ref(false),
  launchInTray = ref(false),
  working = ref(false),
  startupLoaded = ref(false),
  error = ref('')
type Approval = { available: boolean; authorized: boolean; repairable: boolean }
const approval = ref<Approval>()
const approvalPending = ref(false)
const approvalError = ref('')
onMounted(async () => {
  if (desktop)
    try {
      launch.value = await invoke('plugin:autostart|is_enabled')
      launchInTray.value = await invoke('get_start_in_tray')
      startupLoaded.value = true
    } catch (e) {
      error.value = String(e)
      void invoke('journal_ui_error', { message: 'Windows autostart: ' + error.value }).catch(
        () => undefined,
      )
    }
  if (desktop)
    try {
      approval.value = await invoke('zapret_startup_status')
    } catch (e) {
      approvalError.value = String(e)
      void invoke('journal_ui_error', {
        message: 'Zapret autostart: ' + approvalError.value,
      }).catch(() => undefined)
    }
})
async function toggleLaunch() {
  working.value = true
  error.value = ''
  try {
    await invoke('plugin:autostart|' + (launch.value ? 'disable' : 'enable'))
    launch.value = await invoke('plugin:autostart|is_enabled')
  } catch (e) {
    error.value = String(e)
    void invoke('journal_ui_error', { message: 'Windows autostart: ' + error.value }).catch(
      () => undefined,
    )
  } finally {
    working.value = false
  }
}
async function toggleTray() {
  working.value = true
  error.value = ''
  try {
    await invoke('set_start_in_tray', { enabled: !launchInTray.value })
    launchInTray.value = !launchInTray.value
  } catch (e) {
    error.value = String(e)
    void invoke('journal_ui_error', { message: 'Windows tray startup: ' + error.value }).catch(
      () => undefined,
    )
  } finally {
    working.value = false
  }
}
async function changeApproval() {
  approvalPending.value = true
  approvalError.value = ''
  try {
    const command = approval.value?.repairable
      ? 'repair_zapret_startup'
      : approval.value?.authorized
        ? 'revoke_zapret_startup'
        : 'authorize_zapret_startup'
    approval.value = await invoke(command)
  } catch (e) {
    approvalError.value = String(e)
    void invoke('journal_ui_error', { message: 'Zapret autostart: ' + approvalError.value }).catch(
      () => undefined,
    )
  } finally {
    approvalPending.value = false
  }
}
const props = defineProps<{ section: string | null }>()
const theme = defineModel<Theme>('theme', { required: true })
const sections = computed(() => [
  { id: 'appearance', title: tr('Внешний вид', 'Appearance'), icon: 'sun' },
  { id: 'windows', title: tr('Запуск и окно', 'Startup and window'), icon: 'monitor' },
  { id: 'updates', title: tr('Обновления', 'Updates'), icon: 'refresh' },
])
const active = computed(
  () => sections.value.find((section) => section.id === props.section) ?? sections.value[0],
)
const themes = computed(
  () =>
    [
      { id: 'system', label: tr('Системная', 'System'), icon: 'monitor' },
      { id: 'light', label: tr('Светлая', 'Light'), icon: 'sun' },
      { id: 'dark', label: tr('Тёмная', 'Dark'), icon: 'moon' },
    ] satisfies { id: Theme; label: string; icon: string }[],
)
</script>

<template>
  <div class="page-heading">
    <h1 tabindex="-1">{{ tr('Настройки', 'Settings') }}</h1>
    <p>
      {{
        tr(
          'Оформление, параметры приложения и обновления.',
          'Appearance, app preferences and updates.',
        )
      }}
    </p>
  </div>
  <div class="settings-layout">
    <nav class="surface settings-nav" :aria-label="tr('Настройки Obhod', 'Obhod settings')">
      <a
        v-for="item in sections"
        :key="item.id"
        :href="'#/settings?section=' + item.id"
        :aria-current="active.id === item.id ? 'page' : undefined"
      >
        <AppIcon :name="item.icon" :size="18" /> {{ item.title }}
      </a>
    </nav>
    <div v-if="active.id === 'appearance'" class="appearance-stack">
      <section class="surface panel settings-panel language-card" aria-labelledby="language-title">
        <span class="component-icon green"><AppIcon name="globe" :size="23" /></span>
        <div class="language-copy">
          <h2 id="language-title">{{ tr('Язык интерфейса', 'Interface language') }}</h2>
          <p class="panel-description">
            {{ tr('Меняется сразу во всех разделах.', 'Applies immediately to every screen.') }}
          </p>
        </div>
        <div class="segments language-options" role="group" aria-labelledby="language-title">
          <button type="button" lang="ru" :aria-pressed="locale === 'ru'" @click="locale = 'ru'">
            Русский
          </button>
          <button type="button" lang="en" :aria-pressed="locale === 'en'" @click="locale = 'en'">
            English
          </button>
        </div>
      </section>
      <section class="surface panel settings-panel" aria-labelledby="theme-title">
        <h2 id="theme-title">{{ tr('Тема оформления', 'Color theme') }}</h2>
        <div class="theme-options">
          <button
            v-for="item in themes"
            :key="item.id"
            class="theme-option"
            type="button"
            :aria-pressed="theme === item.id"
            @click="theme = item.id"
          >
            <span class="theme-preview" :class="'preview-' + item.id" aria-hidden="true"
              ><i></i><span><b></b><b></b><b></b></span
            ></span>
            <span class="theme-option-label"
              ><AppIcon :name="item.icon" :size="16" /> {{ item.label }}
              <AppIcon v-if="theme === item.id" name="check" :size="16"
            /></span>
          </button>
        </div>
      </section>
    </div>
    <section v-else class="surface panel settings-panel" :aria-label="active.title">
      <template v-if="active.id === 'updates'">
        <h2>{{ tr('Обновления Obhod', 'Obhod updates') }}</h2>
        <div class="setting-row">
          <strong>{{ tr('Текущая версия', 'Current version') }}</strong
          ><code>{{ currentAppVersion }}</code>
        </div>
        <div class="settings-detail">
          <div v-if="availableUpdate.version" class="update-release">
            <div class="update-release-heading">
              <span class="build-icon"><AppIcon name="download" :size="18" /></span>
              <div>
                <h3>{{ tr('Доступно обновление', 'Update available') }}</h3>
                <code>{{ availableUpdate.version }}</code>
              </div>
            </div>
            <p v-if="availableUpdate.notes" class="update-release-notes">
              {{ availableUpdate.notes }}
            </p>
            <button
              class="button primary"
              type="button"
              :disabled="availableUpdate.checking || updateInstallation.phase !== 'idle'"
              @click="installUpdate"
            >
              <AppIcon name="download" :size="16" />
              {{ tr('Обновить Obhod', 'Update Obhod') }}
            </button>
          </div>
          <p
            v-if="availableUpdate.checking || !availableUpdate.version"
            class="panel-description setting-note"
            role="status"
          >
            <AppIcon :name="availableUpdate.checked ? 'check' : 'info'" :size="17" />
            {{
              availableUpdate.checking
                ? tr('Проверяем обновления…', 'Checking for updates…')
                : availableUpdate.checked
                  ? tr('Установлена актуальная версия', 'You are up to date')
                  : availableUpdate.noRelease
                    ? tr('Обновления не обнаружены.', 'No updates found.')
                    : tr('Обновления Obhod через GitHub', 'Obhod updates via GitHub')
            }}
          </p>
          <p v-if="availableUpdate.error" class="form-error" role="alert">
            {{ localizedError(availableUpdate.error, 'update') }}
          </p>
          <div class="settings-actions">
            <button
              class="button"
              type="button"
              :disabled="
                !desktop || availableUpdate.checking || updateInstallation.phase !== 'idle'
              "
              @click="checkForUpdate"
            >
              <AppIcon
                name="refresh"
                :size="16"
                :class="{ 'update-spin': availableUpdate.checking }"
              />
              {{
                availableUpdate.checking
                  ? tr('Проверяем…', 'Checking…')
                  : tr('Проверить обновления', 'Check for updates')
              }}
            </button>
          </div>
        </div>
      </template>
      <template v-else>
        <h2>{{ active.title }}</h2>
        <p v-if="error || engineError" class="form-error" role="alert">
          {{ error ? localizedError(error, 'app') : localizedError(engineError, 'zapret') }}
        </p>
        <label class="setting-row"
          ><strong>{{
            tr('Открывать Obhod при входе в Windows', 'Open Obhod at Windows sign-in')
          }}</strong
          ><input
            class="switch"
            type="checkbox"
            :checked="launch"
            :disabled="!startupLoaded || working"
            @click.prevent="toggleLaunch"
        /></label>
        <label class="setting-row">
          <span>
            <strong>{{
              tr('При входе запускать Obhod в трее', 'Start Obhod in the tray at sign-in')
            }}</strong>
            <span class="setting-caption">
              {{
                tr(
                  'При ручном запуске окно откроется как обычно.',
                  'Opening Obhod manually still shows the window.',
                )
              }}
            </span>
          </span>
          <input
            class="switch"
            type="checkbox"
            :checked="launchInTray"
            :disabled="!startupLoaded || !launch || working"
            @click.prevent="toggleTray"
          />
        </label>
        <label class="setting-row">
          <strong>{{ tr('Запускать zapret вместе с Obhod', 'Start zapret with Obhod') }}</strong>
          <input
            :checked="autoEngine"
            class="switch"
            type="checkbox"
            :disabled="!ready || savingSelection"
            @change="changeAutoStart"
          />
        </label>
        <div
          v-if="autoEngine || approval?.authorized || approval?.repairable || approvalError"
          class="settings-detail"
        >
          <p v-if="approval" class="panel-description setting-note" role="status">
            <AppIcon :name="approval.authorized ? 'check' : 'shield'" :size="17" />
            {{
              approval.authorized
                ? tr(
                    'Автозапуск zapret разрешён. Повторные подтверждения Windows не нужны.',
                    'Zapret startup is authorized. Windows will not ask again for automatic starts.',
                  )
                : approval.available
                  ? tr(
                      'Один раз подтвердите запрос Windows, чтобы zapret запускался автоматически.',
                      'Confirm the Windows prompt once to let zapret start automatically.',
                    )
                  : approval.repairable
                    ? tr(
                        'Файл автозапуска удалён. Его можно восстановить из локальной копии.',
                        'The startup file is missing. You can restore it from a local copy.',
                      )
                    : tr(
                        'Компонент автозапуска zapret отсутствует. Запустите установщик Obhod.',
                        'The zapret startup component is missing. Run the Obhod installer.',
                      )
            }}
          </p>
          <p v-if="approvalError" class="form-error" role="alert">
            {{ localizedError(approvalError, 'zapret') }}
          </p>
          <div v-if="approval?.available || approval?.repairable" class="settings-actions">
            <button
              class="button"
              type="button"
              :disabled="approvalPending"
              @click="changeApproval"
            >
              {{
                approvalPending
                  ? tr('Подождите…', 'Please wait…')
                  : approval.repairable
                    ? tr('Восстановить автозапуск', 'Repair startup')
                    : approval.authorized
                      ? tr('Отозвать разрешение', 'Revoke authorization')
                      : tr('Разрешить автозапуск zapret', 'Authorize zapret startup')
              }}
            </button>
          </div>
        </div>
        <a href="#/telegram" class="text-action setting-row">
          {{ tr('Настроить автозапуск Telegram Proxy', 'Configure Telegram Proxy startup') }}
          <AppIcon name="chevron" :size="16" />
        </a>
        <div class="settings-detail">
          <p class="panel-description setting-note">
            <AppIcon name="monitor" :size="17" />
            {{
              tr(
                'Крестик скрывает окно в трей, а компоненты продолжают работать. Чтобы завершить Obhod, выберите «Выход» в меню значка в трее.',
                'Closing the window hides it in the tray and keeps components running. To quit Obhod, choose Quit from its tray menu.',
              )
            }}
          </p>
        </div>
      </template>
    </section>
  </div>
</template>
