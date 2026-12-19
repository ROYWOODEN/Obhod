<script setup lang="ts">
import { computed, nextTick, onMounted, onUnmounted, ref, watchEffect } from 'vue'
import AppIcon from './components/AppIcon.vue'
import DriverConflictDialog from './components/DriverConflictDialog.vue'
import HomePage from './components/HomePage.vue'
import CatalogPage from './components/CatalogPage.vue'
import DiagnosticsPage from './components/DiagnosticsPage.vue'
import ListsPage from './components/ListsPage.vue'
import ZapretPage from './components/ZapretPage.vue'
import LogsPage from './components/LogsPage.vue'
import TelegramSettings from './components/TelegramSettings.vue'
import SettingsPage from './components/SettingsPage.vue'
import UpdateDialog from './components/UpdateDialog.vue'
import {
  initializeUpdates,
  availableUpdate,
  currentAppVersion,
  installUpdate,
  type Theme,
} from './appState'
import { tr } from './i18n'
import { initializeEngine } from './engine'
import { subscribeProxy } from './telegramProxy'

const navigation = computed(
  () =>
    [
      {
        label: tr('Управление', 'Control'),
        pages: [
          { path: '/', label: tr('Главная', 'Home'), icon: 'home' },
          { path: '/strategies', label: tr('Стратегии', 'Strategies'), icon: 'sliders' },
          { path: '/zapret', label: tr('Настройки Zapret', 'Zapret settings'), icon: 'shield' },
          { path: '/telegram', label: 'Telegram Proxy', icon: 'send' },
          { path: '/lists', label: tr('Списки', 'Lists'), icon: 'list' },
        ],
      },
      {
        label: tr('Наблюдение', 'Monitoring'),
        pages: [
          { path: '/diagnostics', label: tr('Диагностика', 'Diagnostics'), icon: 'pulse' },
          { path: '/logs', label: tr('Журналы', 'Logs'), icon: 'terminal' },
        ],
      },
      {
        label: tr('Приложение', 'Application'),
        pages: [{ path: '/settings', label: tr('Настройки', 'Settings'), icon: 'settings' }],
      },
    ] as const,
)

const pages = computed(() => navigation.value.flatMap(({ pages: entries }) => [...entries]))
const locationHash = ref(window.location.hash.slice(1))
const path = computed(() => locationHash.value.split('?')[0] || '/')
const query = computed(() => new URLSearchParams(locationHash.value.split('?')[1]))
const page = computed(
  () => pages.value.find((entry) => entry.path === path.value) ?? pages.value[0],
)
const main = ref<HTMLElement>()
const mobileMenu = ref(false)
const openMenuButton = ref<HTMLButtonElement>()
const closeMenuButton = ref<HTMLButtonElement>()

const savedTheme = localStorage.getItem('obhod.theme')
const theme = ref<Theme>(savedTheme === 'light' || savedTheme === 'dark' ? savedTheme : 'system')
const themeMedia = window.matchMedia('(prefers-color-scheme: dark)')
const systemDark = ref(themeMedia.matches)
const dark = computed(
  () => theme.value === 'dark' || (theme.value === 'system' && systemDark.value),
)

function updateSystemTheme() {
  systemDark.value = themeMedia.matches
}

function openMenu() {
  mobileMenu.value = true
  void nextTick(() => closeMenuButton.value?.focus())
}

function closeMenu() {
  if (!mobileMenu.value) return
  mobileMenu.value = false
  void nextTick(() => openMenuButton.value?.focus())
}

function updateLocation() {
  const previous = path.value
  const fromMenu = mobileMenu.value
  locationHash.value = window.location.hash.slice(1)
  mobileMenu.value = false
  if (previous !== path.value || fromMenu) {
    void nextTick(() => {
      window.scrollTo(0, 0)
      main.value?.querySelector<HTMLElement>('h1')?.focus({ preventScroll: true })
    })
  }
}

watchEffect(() => {
  document.documentElement.dataset.theme = dark.value ? 'dark' : 'light'
  localStorage.setItem('obhod.theme', theme.value)
  document.title = `${page.value.label} — Obhod`
})

let proxySubscription: ReturnType<typeof subscribeProxy> | undefined
onMounted(() => {
  initializeUpdates()
  void initializeEngine()
  proxySubscription = subscribeProxy()
  window.addEventListener('hashchange', updateLocation)
  themeMedia.addEventListener('change', updateSystemTheme)
})
onUnmounted(() => {
  void proxySubscription?.then((dispose) => dispose())
  window.removeEventListener('hashchange', updateLocation)
  themeMedia.removeEventListener('change', updateSystemTheme)
})
</script>

<template>
  <div class="shell" @keydown.esc="closeMenu">
    <button class="skip-link" type="button" @click="main?.focus()">
      {{ tr('К содержимому', 'Skip to content') }}
    </button>
    <button
      v-if="mobileMenu"
      class="sidebar-overlay"
      type="button"
      :aria-label="tr('Закрыть меню', 'Close menu')"
      tabindex="-1"
      @click="closeMenu"
    ></button>

    <aside id="sidebar" class="sidebar" :class="{ 'is-open': mobileMenu }">
      <a
        class="brand"
        href="#/"
        :aria-label="tr('Obhod — главная', 'Obhod home')"
        @click="page.path === '/' && closeMenu()"
      >
        <span class="brand-mark"><AppIcon name="brand" :size="23" /></span>
        <span>Obhod</span>
      </a>
      <button
        ref="closeMenuButton"
        class="icon-button mobile-close"
        type="button"
        :aria-label="tr('Закрыть меню', 'Close menu')"
        @click="closeMenu"
      >
        <AppIcon name="close" />
      </button>
      <nav class="navigation" :aria-label="tr('Разделы приложения', 'App sections')">
        <div v-for="group in navigation" :key="group.label" class="nav-group">
          <p class="nav-label">{{ group.label }}</p>
          <a
            v-for="entry in group.pages"
            :key="entry.path"
            :href="'#' + entry.path"
            :title="entry.label"
            :aria-label="entry.label"
            :aria-current="page.path === entry.path ? 'page' : undefined"
            @click="page.path === entry.path && closeMenu()"
          >
            <AppIcon :name="entry.icon" :size="19" />
            <span>{{ entry.label }}</span>
          </a>
        </div>
      </nav>
      <div class="sidebar-footer">
        <button
          v-if="availableUpdate.version"
          class="button primary build-update-button"
          type="button"
          :disabled="availableUpdate.checking"
          :title="tr('Обновить до', 'Update to') + ' ' + availableUpdate.version"
          :aria-label="tr('Обновить до', 'Update to') + ' ' + availableUpdate.version"
          @click="installUpdate"
        >
          <AppIcon name="download" :size="19" />
          <span class="build-copy">
            <strong>{{ tr('Обновить Obhod', 'Update Obhod') }}</strong>
            <code>{{ availableUpdate.version }}</code>
          </span>
        </button>
        <a
          v-else
          class="build-card"
          href="#/settings?section=updates"
          :title="tr('Версия и обновления Obhod', 'Obhod version and updates')"
          :aria-label="tr('Версия и обновления Obhod', 'Obhod version and updates')"
        >
          <span class="build-icon"><AppIcon name="layers" :size="17" /></span>
          <span class="build-copy">
            <strong>Obhod</strong>
            <small>{{ tr('Версия приложения', 'App version') }}</small>
          </span>
          <code>{{ currentAppVersion }}</code>
        </a>
      </div>
    </aside>

    <div class="workspace">
      <header class="topbar">
        <div class="breadcrumbs">
          <button
            ref="openMenuButton"
            class="icon-button menu-toggle"
            type="button"
            aria-controls="sidebar"
            :aria-expanded="mobileMenu"
            :aria-label="tr('Открыть меню', 'Open menu')"
            @click="openMenu"
          >
            <AppIcon name="menu" />
          </button>
          <span class="breadcrumb-root">Obhod</span>
          <AppIcon name="chevron" :size="14" />
          <span class="breadcrumb-current">{{ page.label }}</span>
        </div>
        <button
          class="icon-button theme-toggle"
          type="button"
          :aria-label="
            dark
              ? tr('Включить светлую тему', 'Use light theme')
              : tr('Включить тёмную тему', 'Use dark theme')
          "
          :title="dark ? tr('Светлая тема', 'Light theme') : tr('Тёмная тема', 'Dark theme')"
          @click="theme = dark ? 'light' : 'dark'"
        >
          <AppIcon :name="dark ? 'sun' : 'moon'" :size="19" />
        </button>
      </header>

      <main ref="main" class="content" tabindex="-1">
        <HomePage v-if="page.path === '/'" />
        <CatalogPage v-else-if="page.path === '/strategies'" />
        <ZapretPage v-else-if="page.path === '/zapret'" />
        <ListsPage v-else-if="page.path === '/lists'" :ipset="query.get('file') === 'ipset'" />
        <DiagnosticsPage
          v-else-if="page.path === '/diagnostics'"
          :strategy="query.get('strategy')"
        />
        <LogsPage v-else-if="page.path === '/logs'" :source="query.get('source') ?? ''" />
        <div v-else-if="page.path === '/telegram'">
          <div class="page-heading">
            <h1 tabindex="-1">Telegram Proxy</h1>
            <p>
              {{
                tr(
                  'Настройка локального подключения Telegram Desktop.',
                  'Configure the local Telegram Desktop connection.',
                )
              }}
            </p>
          </div>
          <section class="surface panel"><TelegramSettings /></section>
        </div>
        <SettingsPage v-else v-model:theme="theme" :section="query.get('section')" />
      </main>
    </div>
  </div>
  <DriverConflictDialog />
  <UpdateDialog />
</template>
