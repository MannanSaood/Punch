<script lang="ts" module>
  // Round ends, one weight.
  const PATHS = {
    up: 'M12 20V4M5 11l7-7 7 7',
    down: 'M12 4v16M5 13l7 7 7-7',
    back: 'M20 12H4M11 5l-7 7 7 7',
    go: 'M9 5l7 7-7 7',
    left: 'M19 12H5M11 6l-6 6 6 6',
    right: 'M5 12h14M13 6l6 6-6 6',
    home: 'M4 11l8-7 8 7v9H4z',
    devices: 'M3 5h18v11H3zM8 20h8M12 16v4',
    person: 'M8.5 8a3.5 3.5 0 1 0 7 0a3.5 3.5 0 1 0-7 0M4.5 20a7.5 6 0 0 1 15 0',
    phone: 'M7 3h10v18H7zM11 18h2',
    history: 'M12 4a8 8 0 1 0 8 8M12 8v4l3 2M20 4v5h-5',
    settings: 'M4 7h9M17 7h3M4 17h3M11 17h9M13 4.5h4v5h-4zM7 14.5h4v5H7z',
    terminal: 'M4 5h16v14H4zM7 9l3 3-3 3M12 15h5',
    port: 'M8 4v5M16 4v5M5 9h14v4a7 7 0 0 1-14 0zM12 20v2',
    chat: 'M4 5h16v11H10l-5 4v-4H4z',
    file: 'M6 3h8l4 4v14H6zM14 3v4h4',
    image: 'M4 4h16v16H4zM4 16l5-5 4 4 3-3 4 4M15 8h.01',
    folder: 'M3 6h6l2 2.5h10V19H3z',
    clipboard: 'M9 3h6v4H9zM9 5H5v16h14V5h-4',
    copy: 'M8 8h12v12H8zM16 8V4H4v12h4',
    share: 'M12 15V4M7 9l5-5 5 5M5 13v7h14v-7',
    scan: 'M4 8V4h4M16 4h4v4M20 16v4h-4M8 20H4v-4M9 9h6v6H9z',
    edit: 'M4 20l1-5L16 4l4 4L9 19zM13 7l4 4',
    x: 'M5 5l14 14M19 5L5 19',
    ok: 'M4 13l5 5L20 7',
    warn: 'M12 3l10 18H2zM12 10v5M12 17.5v1',
    plus: 'M12 4v16M4 12h16',
    lock: 'M6 11h12v9H6zM8.5 11V8a3.5 3.5 0 0 1 7 0v3',
    previous: 'M19 5l-10 7 10 7zM5 5v14',
    next: 'M5 5l10 7-10 7zM19 5v14',
    playPause: 'M4 5l8 7-8 7zM16 5v14M20 5v14',
    quieter: 'M4 9h4l5-4v14l-5-4H4zM17 12h4',
    louder: 'M4 9h4l5-4v14l-5-4H4zM19 10v4M17 12h4',
    keyboard: 'M2 6h20v12H2zM6 10h.01M10 10h.01M14 10h.01M18 10h.01M7 14h10',
    mute: 'M4 9h4l5-4v14l-5-4H4zM17 9.5l5 5M22 9.5l-5 5',
    remote: 'M8 2.5h8v19H8zM12 6.5v.1M10.5 11h3M10.5 15h3',
    pointer: 'M6 3l13 9-6 1.5L10 20z',
    play: 'M8 5l11 7-11 7z',
    vibration: 'M8 4h8v16H8zM4 9v6M20 9v6',
    notice: 'M4 5h16v14H4zM8 10h8M8 14h5',
    ring: 'M6 17v-6a6 6 0 0 1 12 0v6l2 2H4zM10.5 21.5h3',
    link: 'M10 14a4 4 0 0 0 5.7 0l3.5-3.5a4 4 0 0 0-5.7-5.7L12 6.3M14 10a4 4 0 0 0-5.7 0l-3.5 3.5a4 4 0 0 0 5.7 5.7L12 17.7',
    cast: 'M3 8V4h18v15h-7M3 12a7 7 0 0 1 7 7M3 16a3 3 0 0 1 3 3',
    net: 'M12 19v.1M8 15a6 6 0 0 1 8 0M5 11.5a10 10 0 0 1 14 0',
  }
  export type IconName = keyof typeof PATHS
</script>

<script lang="ts">
  let { name, size = 24, weight = 1.8 }: { name: IconName; size?: number; weight?: number } = $props()
</script>

<svg width={size} height={size} viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width={weight} stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d={PATHS[name]} /></svg>
