// Runs in the page: what every page has to keep, and a hand that presses buttons.
export function helpers() {
  const shown = (it: Element) => it.checkVisibility({ visibilityProperty: true }) && !it.closest('[aria-hidden=true]')
  const name = (it: Element) =>
    (it.getAttribute('aria-label') ??
      it.getAttribute('aria-labelledby')?.split(' ').map((id) => document.getElementById(id)?.textContent).join(' ') ??
      ((it as HTMLInputElement).labels?.[0]?.textContent || it.textContent) ?? '').trim().replace(/\s+/g, ' ')
  const press = (text: string) => {
    const all = [...document.querySelectorAll<HTMLElement>('button, label, input, summary')].filter(shown)
    const it = all.find((one) => name(one) === text) ?? all.find((one) => name(one).startsWith(text))
    if (!it) throw new Error(`no control "${text}" in: ${all.map(name).join(' | ')}`)
    it.focus()
    it.click()
  }

  const parse = (color: string) => {
    const [r = 0, g = 0, b = 0, a = 1] = (color.match(/[\d.]+/g) ?? []).map(Number)
    return [r, g, b, a] as const
  }
  type Color = readonly [number, number, number, number]
  const over = (top: Color, under: Color): Color => {
    const mix = (index: 0 | 1 | 2) => top[index] * top[3] + under[index] * (1 - top[3])
    return [mix(0), mix(1), mix(2), 1]
  }
  const light = ([r, g, b]: Color) => {
    const part = (it: number) => ((it /= 255) <= 0.04045 ? it / 12.92 : ((it + 0.055) / 1.055) ** 2.4)
    return 0.2126 * part(r) + 0.7152 * part(g) + 0.0722 * part(b)
  }
  const ground = (it: Element | null): Color => {
    if (!it) return [8, 8, 8, 1]
    const own = parse(getComputedStyle(it).backgroundColor)
    return own[3] === 1 ? own : over(own, ground(it.parentElement))
  }
  const contrast = (it: Element) => {
    const under = ground(it)
    const [a, b] = [light(over(parse(getComputedStyle(it).color), under)), light(under)]
    return (Math.max(a, b) + 0.05) / (Math.min(a, b) + 0.05)
  }

  function check(page: string): string[] {
    const wrong: string[] = []
    const titles = [...document.querySelectorAll('h1')].filter(shown)
    if (titles.length !== 1 || !titles[0]!.textContent!.trim()) wrong.push(`${titles.length} titles`)
    const wide = document.documentElement
    if (wide.scrollWidth > innerWidth) wrong.push(`the page is ${wide.scrollWidth} wide in ${innerWidth}`)
    for (const box of document.querySelectorAll('#page, .sheet, .active, .nav, .host'))
      if (box.scrollWidth > box.clientWidth + 1) wrong.push(`${box.className} is ${box.scrollWidth} wide in ${box.clientWidth}`)
    for (const it of document.querySelectorAll<HTMLElement>('button, input, select, a, [tabindex="0"]')) {
      if (!shown(it) || it.closest('.xterm')) continue
      if (!name(it)) wrong.push(`no name: ${it.outerHTML.slice(0, 120)}`)
      const box = (it.closest('label') ?? it).getBoundingClientRect()
      if (box.height < 31.5 && !it.matches('.switch')) wrong.push(`only ${box.height} high: ${name(it)}`)
      if (box.left < -1 || box.right > innerWidth + 1) wrong.push(`outside: ${name(it)}`)
      if (/onclick|javascript:|https?:/.test(it.outerHTML)) wrong.push(`a link: ${name(it)}`)
    }
    for (const it of document.querySelectorAll<HTMLElement>('button, select, summary, input[type=radio], input[type=checkbox], label:has(input[type=radio], input[type=checkbox])')) {
      if (!shown(it) || it.closest('.xterm')) continue
      const hand = !it.matches(':disabled, [aria-disabled=true]')
      if ((getComputedStyle(it).cursor === 'pointer') !== hand) wrong.push(`${hand ? 'no hand' : 'a hand'} over: ${name(it)}`)
    }
    const text = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT)
    const rem = parseFloat(getComputedStyle(document.documentElement).fontSize) / 16
    while (text.nextNode()) {
      const said = text.currentNode.textContent!.trim()
      const it = text.currentNode.parentElement!
      if (!said || !shown(it) || it.closest('.xterm, script, style, .sr')) continue
      const style = getComputedStyle(it)
      const height = parseFloat(style.fontSize)
      if (/undefined|NaN|\[object|\bnull\b/.test(said)) wrong.push(`broken text: ${said}`)
      if (/[\u2013\u2014\u202e\u200b]/.test(said)) wrong.push(`a character that must not be there: ${said}`)
      if (height < 12.9 * rem) wrong.push(`${height}px text: ${said}`)
      const least = it.closest(':disabled') ? 3 : 4.5
      if (contrast(it) < least) wrong.push(`contrast ${contrast(it).toFixed(2)}: ${said}`)
      const font = it.closest('.machine, .big-code, .code, kbd') ? '"Punch Code"' : /^"Punch (Sans|Code)"/.exec(style.fontFamily)?.[0]
      if (!font || !style.fontFamily.startsWith(font)) wrong.push(`in ${style.fontFamily}: ${said}`)
      else if (!document.fonts.check(`${style.fontWeight} 16px ${font}`)) wrong.push(`${font} is not there`)
      const box = it.getBoundingClientRect()
      if (box.right > innerWidth + 1) wrong.push(`text outside: ${said}`)
    }
    if (page === 'index' && document.activeElement === document.body) wrong.push('nothing has the focus')
    return wrong
  }
  Object.assign(window, { press, check, nameOf: name })
}
