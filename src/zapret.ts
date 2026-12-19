import { computed, reactive, ref, watch } from 'vue'

export const files = [
  'list-general-user.txt',
  'list-exclude-user.txt',
  'ipset-exclude-user.txt',
  'ipset-all.txt',
] as const
export type ListFile = (typeof files)[number]
export const referenceFiles = ['list-general.txt', 'list-exclude.txt', 'ipset-exclude.txt'] as const
type SourceFile = ListFile | (typeof referenceFiles)[number]

export interface Strategy {
  id: string
  name: string
  file: string
}

export interface Build {
  version: string
  strategies: Strategy[]
  original: Partial<Record<SourceFile, string>>
}

export const bundledBuild = ref<Build>()
export const strategies = computed(() => bundledBuild.value?.strategies ?? [])
export const lists = reactive<Partial<Record<ListFile, string>>>({})
export const listDrafts = reactive<Partial<Record<ListFile, string>>>({})
export const selected = ref('')
export const selectedStrategy = computed(
  () => strategies.value.find((strategy) => strategy.id === selected.value) ?? strategies.value[0],
)
export const strategyLabel = (strategy: Strategy) =>
  `#${strategies.value.indexOf(strategy) + 1} ${strategy.name}`

const favoriteStorage = 'obhod.strategy-favorites'
function loadFavorites(): string[] {
  try {
    const saved: unknown = JSON.parse(localStorage.getItem(favoriteStorage) ?? '[]')
    return Array.isArray(saved)
      ? saved.filter((value): value is string => typeof value === 'string')
      : []
  } catch {
    return []
  }
}

const favorites = reactive(new Set(loadFavorites()))
watch(
  () => [...favorites],
  (value) => localStorage.setItem(favoriteStorage, JSON.stringify(value)),
)
const favoriteKey = (strategy: string) => JSON.stringify(['bundled-flowseal', strategy])
export const isFavorite = (strategy: string) => favorites.has(favoriteKey(strategy))
export function setFavorite(strategy: string, value: boolean) {
  const key = favoriteKey(strategy)
  if (value) favorites.add(key)
  else favorites.delete(key)
}

export function getList(file: ListFile) {
  if (file === 'ipset-all.txt') return lists[file] ?? ''
  return lists[file] ?? bundledBuild.value?.original[file] ?? ''
}

const isEntry = (line: string) => Boolean(line.trim()) && !line.trimStart().startsWith('#')
const entryKey = (line: string) => line.trim().replace(/\.$/, '').toLowerCase()
export const countEntries = (text: string) => text.split('\n').filter(isEntry).length

export function tidyList(text: string, mode: 'sort' | 'dedupe') {
  const lines = text.split('\n')
  if (mode === 'sort') {
    const values = lines
      .filter(isEntry)
      .sort((a, b) => entryKey(a).localeCompare(entryKey(b), 'en', { numeric: true }))
    let index = 0
    return lines.map((line) => (isEntry(line) ? values[index++] : line)).join('\n')
  }
  const seen = new Set<string>()
  return lines
    .filter((line) => {
      if (!isEntry(line)) return true
      const value = entryKey(line)
      if (seen.has(value)) return false
      seen.add(value)
      return true
    })
    .join('\n')
}
