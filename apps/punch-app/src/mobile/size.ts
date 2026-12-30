/** Watches how large the person wants text, because the web view tells nobody.
 * Sets what `style.css` needs. */
export function watchTextSize() {
  const probe = (size: string) => {
    const it = document.createElement('div')
    it.ariaHidden = 'true'
    it.textContent = 'x'
    it.style.cssText = `position:fixed;top:0;left:0;visibility:hidden;pointer-events:none;line-height:1;font-size:${size}`
    document.body.append(it)
    return it
  }
  // The web view enlarges both. The size of the page itself is only in `rem`.
  const fixed = probe('100px')
  const own = probe('6.25rem')
  const measure = () => {
    const root = document.documentElement
    const size = own.offsetHeight / 100 || 1
    root.style.setProperty('--s', String(size))
    root.style.setProperty('--z', String(fixed.offsetHeight / 100 || 1))
    root.classList.toggle('big', size >= 1.3)
  }
  const sizes = new ResizeObserver(measure)
  sizes.observe(own)
  measure()
  return () => {
    sizes.disconnect()
    fixed.remove()
    own.remove()
  }
}
