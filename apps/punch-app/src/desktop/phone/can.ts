/** The web view of some Linux desktops cannot show the pictures. */
export const canSee = () => 'VideoDecoder' in globalThis
