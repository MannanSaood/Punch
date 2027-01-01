// Only the web view of Windows can capture the screen this way.
export const canCast = () =>
  'MediaStreamTrackProcessor' in globalThis && 'VideoEncoder' in globalThis && !!navigator.mediaDevices?.getDisplayMedia
