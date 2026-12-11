// The theme switch, the documentation menu, copy buttons and the table of contents.
// Every page works without this script.

document.querySelectorAll('[data-theme-toggle]').forEach((button) => {
  const label = () => {
    const dark = document.documentElement.classList.contains('dark')
    button.setAttribute('aria-label', dark ? 'Switch to light theme' : 'Switch to dark theme')
  }
  label()
  button.addEventListener('click', () => {
    const dark = document.documentElement.classList.toggle('dark')
    try {
      localStorage.setItem('theme', dark ? 'dark' : 'light')
    } catch {
      // The theme still applies to this page.
    }
    label()
  })
})

// The documentation menu: a full-screen panel on small screens.
{
  const button = document.querySelector('[data-menu-button]')
  const menu = document.querySelector('[data-menu]')
  if (button && menu) {
    const setOpen = (open) => {
      menu.toggleAttribute('data-open', open)
      button.setAttribute('aria-expanded', String(open))
      button.setAttribute('aria-label', open ? 'Close the documentation menu' : 'Open the documentation menu')
      document.body.classList.toggle('overflow-hidden', open)
    }
    button.addEventListener('click', () => setOpen(!menu.hasAttribute('data-open')))
    menu.addEventListener('click', (event) => event.target.closest('a') && setOpen(false))
    document.addEventListener('keydown', (event) => {
      if (event.key === 'Escape' && menu.hasAttribute('data-open')) {
        setOpen(false)
        button.focus()
      }
    })
    matchMedia('(min-width: 64rem)').addEventListener('change', () => setOpen(false))
  }
}

// Copy buttons: for the install command, and for each code block.
const copy = async (button, text) => {
  try {
    await navigator.clipboard.writeText(text)
  } catch {
    return
  }
  button.querySelector('.copy-icon')?.classList.add('hidden')
  button.querySelector('.check-icon')?.classList.remove('hidden')
  button.setAttribute('aria-label', 'Copied')
  setTimeout(() => {
    button.querySelector('.copy-icon')?.classList.remove('hidden')
    button.querySelector('.check-icon')?.classList.add('hidden')
    button.setAttribute('aria-label', 'Copy')
  }, 2000)
}

document.querySelectorAll('[data-copy]').forEach((button) => {
  const source = button.parentElement.querySelector('[data-copy-source]')
  button.addEventListener('click', () => copy(button, source.textContent))
})

document.querySelectorAll('.prose pre').forEach((pre) => {
  const button = document.createElement('button')
  button.type = 'button'
  button.className =
    'absolute top-2 right-2 grid size-7 place-items-center rounded-md border bg-background text-muted-foreground opacity-0 transition-opacity hover:text-foreground focus-visible:opacity-100 group-hover:opacity-100'
  button.setAttribute('aria-label', 'Copy')
  button.innerHTML =
    '<svg class="copy-icon size-3.5" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><rect width="14" height="14" x="8" y="8" rx="2"/><path d="M4 16c-1.1 0-2-.9-2-2V4c0-1.1.9-2 2-2h10c1.1 0 2 .9 2 2"/></svg><svg class="check-icon hidden size-3.5" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M20 6 9 17l-5-5"/></svg>'
  button.addEventListener('click', () => copy(button, pre.innerText.replace(/\n$/, '')))
  const frame = pre.parentElement.matches('figure') ? pre.parentElement : pre
  const wrapper = document.createElement('div')
  wrapper.className = 'group relative'
  frame.replaceWith(wrapper)
  wrapper.append(frame, button)
})

// The table of contents marks the heading that is on screen.
{
  const links = [...document.querySelectorAll('[data-toc] a')]
  const headings = links.map((link) => document.getElementById(decodeURIComponent(link.hash.slice(1)))).filter(Boolean)
  if (headings.length) {
    const mark = () => {
      let current = headings[0]
      for (const heading of headings) {
        if (heading.getBoundingClientRect().top <= 96) current = heading
      }
      links.forEach((link) => {
        const active = decodeURIComponent(link.hash.slice(1)) === current.id
        if (active) link.setAttribute('aria-current', 'true')
        else link.removeAttribute('aria-current')
      })
    }
    addEventListener('scroll', mark, { passive: true })
    mark()
  }
}
