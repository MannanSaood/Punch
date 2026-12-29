// Drawn here, because the packaged fonts have no such characters.
export const icons = {
  home: 'M3 9l7-6 7 6v8H3z',
  devices: 'M2 4h11v8H2zM5 16h5M14.5 8H18v8h-3.5z',
  phone: 'M6 2h8v16H6zM9 15.5h2',
  computer: 'M2 3h16v11H2zM7 17h6',
  port: 'M7 2v5M13 2v5M4.5 7h11v3.5a5.5 5.5 0 0 1-11 0zM10 16v3',
  terminal: 'M2 3h16v14H2zM5 7l3 3-3 3M10 13h5',
  chat: 'M3 3h14v10H9l-4 4v-4H3z',
  history: 'M10 5v5l3.5 2M2.5 10a7.5 7.5 0 1 0 15 0a7.5 7.5 0 1 0-15 0',
  settings: 'M2 6h9M15 6h3M2 14h3M9 14h9M13 4v4M7 12v4',
  send: 'M10 14V3M5.5 7.5L10 3l4.5 4.5M3 17h14',
  receive: 'M10 3v11M5.5 9.5L10 14l4.5-4.5M3 17h14',
  code: 'M7 3L5 17M15 3l-2 14M3 7h14M3 13h14',
  file: 'M4 2h8l4 4v12H4zM12 2v4h4',
  offline: 'M3 3l14 14M4 9a9 9 0 0 1 3-2M10 6a9 9 0 0 1 6 3M7 12.5a4 4 0 0 1 5 0M10 16v.5',
  close: 'M4 4l12 12M16 4L4 16',
  plus: 'M10 3v14M3 10h14',
  next: 'M8 4l6 6-6 6',
  stop: 'M5 5h10v10H5z',
}
export type IconName = keyof typeof icons
