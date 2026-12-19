<script setup lang="ts">
const paths: Record<string, string> = {
  brand: 'M4 17h4a4 4 0 0 0 4-4v-2a4 4 0 0 1 4-4h4M16 3l4 4-4 4M4 7h3m10 10h3',
  home: 'm3 10 9-7 9 7v9a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z M9 21v-7h6v7',
  sliders: 'M4 7h16M4 17h16M8 4v6m8 4v6',
  layers: 'm12 3 9 5-9 5-9-5 9-5ZM3 12l9 5 9-5M3 16l9 5 9-5',
  list: 'M9 5h11M9 12h11M9 19h11M4 5h.01M4 12h.01M4 19h.01',
  pulse: 'M2 12h5l3-7 4 14 3-7h5',
  terminal:
    'M5 4h14a2 2 0 0 1 2 2v12a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V6a2 2 0 0 1 2-2Zm2 5 3 3-3 3m6 0h4',
  settings:
    'M10 3h4l.6 3 1.7 1 2.9-1 2 3.4-2.2 2v2l2.2 2-2 3.4-2.9-1-1.7 1-.6 3h-4l-.6-3-1.7-1-2.9 1-2-3.4 2.2-2v-2l-2.2-2 2-3.4 2.9 1 1.7-1L10 3Zm5 9a3 3 0 1 0-6 0 3 3 0 0 0 6 0Z',
  sun: 'M12 2v2m0 16v2M4.9 4.9l1.4 1.4m11.4 11.4 1.4 1.4M2 12h2m16 0h2M4.9 19.1l1.4-1.4M17.7 6.3l1.4-1.4M17 12a5 5 0 1 1-10 0 5 5 0 0 1 10 0Z',
  moon: 'M20.9 13.3A9 9 0 0 1 10.7 3.1a9 9 0 1 0 10.2 10.2Z',
  monitor: 'M4 4h16a1 1 0 0 1 1 1v12H3V5a1 1 0 0 1 1-1Zm8 13v4m-4 0h8',
  flask: 'M9 3h6m-5 0v6L4 18a2 2 0 0 0 2 3h12a2 2 0 0 0 2-3l-6-9V3M8 14h8',
  shield: 'M12 22s7-3 7-10V5l-7-3-7 3v7c0 7 7 10 7 10Zm-2-10 1.5 1.5L15 10',
  send: 'm22 2-7 20-4-9-9-4 20-7ZM22 2 11 13',
  play: 'M8 5v14l11-7L8 5Z',
  stop: 'M6 6h12v12H6z',
  power: 'M12 2v10M6 5a9 9 0 1 0 12 0',
  chevron: 'm9 18 6-6-6-6',
  down: 'm6 9 6 6 6-6',
  arrow: 'M5 12h14m-6-6 6 6-6 6',
  search: 'm21 21-5-5m2-5a7 7 0 1 1-14 0 7 7 0 0 1 14 0Z',
  check: 'm5 12 4 4L19 6',
  refresh: 'M20 5v5h-5M4 19v-5h5M20 10a8 8 0 0 0-14-4M4 14a8 8 0 0 0 14 4',
  download: 'M12 3v12m-5-5 5 5 5-5M4 16v3a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2v-3',
  plus: 'M12 5v14M5 12h14',
  menu: 'M4 6h16M4 12h16M4 18h16',
  close: 'm6 6 12 12M6 18 18 6',
  star: 'm12 3 2.8 5.7 6.2.9-4.5 4.4 1.1 6.2-5.6-3-5.6 3 1.1-6.2L3 9.6l6.2-.9L12 3Z',
  globe:
    'M22 12a10 10 0 1 1-20 0 10 10 0 0 1 20 0ZM2 12h20m-10-10a17 17 0 0 1 0 20 17 17 0 0 1 0-20Z',
  inbox: 'M5 5h14l3 9v5H2v-5l3-9Zm-3 9h6l1 2h6l1-2h6',
  trash: 'M4 7h16M9 7V4h6v3m3 0-1 13H7L6 7m4 4v5m4-5v5',
  arrowUp: 'M7 17 17 7M7 7h10v10',
  info: 'M22 12a10 10 0 1 1-20 0 10 10 0 0 1 20 0ZM12 11v5m0-8h.01',
  edit: 'm14 5 5 5M4 20l4-1 12-12-4-4L4 15v5Z',
}

defineProps<{ name: string; size?: number }>()
</script>

<template>
  <svg
    :width="size ?? 20"
    :height="size ?? 20"
    viewBox="0 0 24 24"
    fill="none"
    stroke="currentColor"
    stroke-width="1.7"
    stroke-linecap="round"
    stroke-linejoin="round"
    aria-hidden="true"
  >
    <path :d="paths[name]" />
  </svg>
</template>
