(() => {
  'use strict'
  const $ = selector => document.querySelector(selector)
  const storm = $('#storm'), skip = $('#skip'), motion = $('#motion')
  let sky = $('#sky')
  // Picture selects by format support, but won't retry a failed AVIF fetch.
  const opening = $('.still img')
  function retryWebP() {
    for (const source of opening.parentElement.querySelectorAll('source[type="image/avif"]')) source.remove()
  }
  if (opening.complete && !opening.naturalWidth) retryWebP()
  else opening.addEventListener('error', retryWebP, {once:true})
  const reduced = matchMedia('(prefers-reduced-motion: reduce)')
  let reduceMotion = reduced.matches
  const coarse = matchMedia('(pointer: coarse)').matches
  const economy = coarse || navigator.hardwareConcurrency <= 6 || navigator.deviceMemory <= 4
  const savePower = navigator.connection?.saveData || navigator.deviceMemory <= 2 || navigator.hardwareConcurrency <= 2

  // Keep navigation independent of image decoding and shader startup.
  // Browsers without JS see links too.
  let revealAt = null, auto, elapsed = 0, previous = 0, frame = 0
  let inView = false, paused = false, worker, deadline, ready = false, resized = true
  const poster = $('#still-mode'), preference = 'hookecho.still'
  const limited = savePower || !sky.transferControlToOffscreen || !window.Worker || !window.IntersectionObserver
  let still = limited, slowWindows = 0
  try { still ||= localStorage.getItem(preference) === '1' } catch {}
  poster.addEventListener('click', () => {
    try { localStorage.setItem(preference,'1') } catch {}
    fallback()
    $('[data-primary]').focus({preventScroll:true})
  })

  function reveal(instant = false) {
    if (revealAt !== null && !instant) return
    clearTimeout(auto)
    // The links have their own clock. Allow an automatic lift to finish
    // warming up behind them, but never start late after a manual skip.
    if (instant && !sky.classList.contains('active')) stopWorker()
    const focusAction = document.activeElement === skip && skip.matches(':focus-visible') && inView
    revealAt = performance.now() - (instant ? HOOKECHO.liftMs : 0)
    storm.classList.toggle('immediate', instant)
    storm.classList.add('revealed')
    poster.hidden = !sky.classList.contains('active')
    if (focusAction) {
      storm.classList.add('immediate')
      $('[data-primary]').focus({preventScroll:true})
    }
  }
  function start(delay = HOOKECHO.introMs) {
    clearTimeout(auto)
    elapsed = previous = 0
    revealAt = null
    storm.classList.remove('revealed','immediate')
    if (still || reduceMotion) reveal(true)
    else auto = setTimeout(() => reveal(), delay)
    setPaused(false)
  }
  function setPaused(value) {
    paused = value
    const label = paused ? 'Resume storm animation' : 'Pause storm animation'
    motion.setAttribute('aria-label', label)
    motion.title = label
    motion.querySelector('use').setAttribute('href', paused ? '#play' : '#stop')
    schedule()
  }
  skip.addEventListener('click', () => reveal(true))
  motion.addEventListener('click', () => setPaused(!paused))
  document.addEventListener('keydown', event => {
    if (revealAt !== null || !inView || event.altKey || event.ctrlKey || event.metaKey) return
    if (['Escape','Enter',' ','Tab'].includes(event.key) && (document.activeElement === skip || document.activeElement === document.body)) {
      event.preventDefault()
      reveal(true)
      $('[data-primary]').focus({preventScroll:true})
    }
  })
  $('#again').addEventListener('click', event => {
    event.preventDefault()
    try { localStorage.removeItem(preference) } catch {}
    still = limited
    slowWindows = 0
    poster.hidden = true
    window.scrollTo({top:0,behavior:'instant'})
    start()
    if (event.detail === 0) {
      const target = revealAt !== null ? $('[data-primary]') : skip
      target.focus({preventScroll:true})
    } else event.currentTarget.blur()
  })
  $('#enter').addEventListener('click', event => {
    event.preventDefault()
    $('#site').focus({preventScroll:true})
    $('#site').scrollIntoView({behavior:reduceMotion ? 'instant' : 'smooth'})
  })

  // Switch between actual HookEcho views of the same archived KTLX storm.
  const screen = $('#screen'), views = document.querySelectorAll('#views button')
  // Native lazy loading may fetch more than a viewport ahead. Wait for the
  // first scroll toward the showcase so it won't compete with the storm.
  if (window.IntersectionObserver) {
    const showcase = new IntersectionObserver(([entry]) => {
      if (!entry.isIntersecting) return
      showcase.disconnect()
      if (!screen.hasAttribute('src')) screen.src = screen.dataset.src
    }, {rootMargin:'100px'})
    showcase.observe(screen)
  } else screen.src = screen.dataset.src
  views[0].dataset.image = screen.dataset.src
  views[0].dataset.alt = screen.alt
  for (const button of views) button.addEventListener('click', () => {
    for (const view of views) view.setAttribute('aria-pressed', String(view === button))
    screen.src = button.dataset.image
    screen.alt = button.dataset.alt
    if (!reduceMotion) screen.animate?.([{opacity:.35},{opacity:1}],{duration:340})
    if (screen.getBoundingClientRect().top < -16) {
      screen.scrollIntoView({block:'nearest',behavior:reduceMotion ? 'instant' : 'smooth'})
    }
  })

  // Start at screen density up to 1440p. Reduce the cloud pass first.
  // On very large screens, try HD before falling back to the still.
  const output = economy ? 2400000 : 3686400
  const hd = economy ? 1280000 : 2073600
  const minimum = economy ? 180000 : 440000
  const initial = economy ? 320000 : 1050000
  const maximum = economy ? 960000 : 2304000
  let width, height, cloudWidth, cloudHeight, budget, displayBudget, samples = 0, duration = 0
  function adapt(delta) {
    if (!delta) return
    duration += delta
    if (++samples < 10 && duration < 300) return
    const ms = duration/samples
    samples = duration = 0
    if (ms > 33 && width*height > hd*1.05 && budget < initial) {
      displayBudget = hd
      resized = true
      return
    }
    slowWindows = ms > 45 && budget === minimum ? slowWindows + 1 : 0
    if (slowWindows >= 2 || (ms > 100 && budget === minimum)) return fallback()
    const next = ms > 33 ? Math.max(minimum, Math.round(budget*.75))
               : ms < 19 ? Math.min(maximum, Math.round(budget*1.35)) : budget
    if (next !== budget) { budget = next; resized = true }
  }
  function visible() {
    return inView && !document.hidden && !reduceMotion && !paused
  }
  function schedule() {
    cancelAnimationFrame(frame)
    previous = 0
    if (!visible()) {
      if (!sky.classList.contains('active')) stopWorker()
      return
    }
    if (!worker && !still && revealAt === null) initialize()
    if (ready) frame = requestAnimationFrame(paint)
  }
  function paint(now) {
    if (!visible() || !ready) return
    if (resized) {
      const w = Math.max(1,storm.clientWidth), h = Math.max(1,storm.clientHeight)
      const ratio = Math.min(window.devicePixelRatio || 1,Math.sqrt(displayBudget/(w*h)))
      width = Math.max(1,Math.round(w*ratio))
      height = Math.max(1,Math.round(h*ratio))
      const scale = Math.min(1,Math.sqrt(budget/(width*height)))
      cloudWidth = Math.max(1,Math.round(width*scale))
      cloudHeight = Math.max(1,Math.round(height*scale))
      resized = false
    }
    // Quintic easing leaves the opening and closing camera velocities at zero.
    const x = revealAt === null ? 0 : Math.min(1,Math.max(0,(now-revealAt)/Math.max(1,HOOKECHO.liftMs)))
    const lift = x*x*x*(x*(6*x-15)+10)
    ready = false
    worker.postMessage({width,height,cloudWidth,cloudHeight,time:elapsed,lift})
  }
  function onFrame({data}) {
    if (data === 'still') return fallback()
    ready = true
    if (data === 'drawn') {
      const now = performance.now(), delta = previous ? now - previous : 0
      previous = now
      elapsed += Math.min(delta,100)*.001
      // A draw message means submitted. The next draw follows a signaled
      // fence, so the first frame is ready to replace the sharp poster.
      if (delta && !sky.classList.contains('active')) {
        clearTimeout(deadline)
        sky.classList.add('active')
        motion.hidden = false
        poster.hidden = revealAt === null
      }
      adapt(delta)
    }
    if (ready && visible()) frame = requestAnimationFrame(paint)
  }
  function stopWorker() {
    clearTimeout(deadline)
    cancelAnimationFrame(frame)
    if (!worker) return
    worker.onmessage = worker.onerror = null
    worker.terminate()
    worker = null
    ready = false
    previous = samples = duration = 0
    motion.hidden = poster.hidden = true
    // A transferred canvas cannot be transferred a second time on replay.
    const fresh = sky.cloneNode(false)
    fresh.classList.remove('active')
    sky.replaceWith(fresh)
    sky = fresh
  }
  function fallback() {
    still = true
    stopWorker()
    if (revealAt === null) reveal(true)
  }
  function initialize() {
    let url
    try {
      // Show the poster first. Transfer the surface, never the 8 MiB texture.
      url = URL.createObjectURL(new Blob([$('#stormVolume').textContent],{type:'text/javascript'}))
      worker = new Worker(url)
      worker.onmessage = onFrame
      worker.onerror = fallback
      budget = initial
      displayBudget = output
      resized = true
      const canvas = sky.transferControlToOffscreen()
      worker.postMessage({canvas,economy,fragment:$('#stormFragment').textContent,config:HOOKECHO},[canvas])
      deadline = setTimeout(fallback, HOOKECHO.introMs + HOOKECHO.liftMs)
    } catch { fallback() }
    finally { if (url) URL.revokeObjectURL(url) }
  }
  // Count time already spent receiving the page toward the first hold.
  // Replays always start with a fresh hold.
  start(Math.max(120,HOOKECHO.introMs - performance.now()))
  if (!window.IntersectionObserver) {
    document.documentElement.classList.remove('cinema')
    return
  }
  window.addEventListener('resize', () => { resized = true })
  // If the links are revealed by a keypress, never leave focus invisible.
  storm.addEventListener('focusin', event => {
    if (event.target !== skip && event.target.matches(':focus-visible')) storm.classList.add('immediate')
  })
  document.addEventListener('visibilitychange', schedule)
  reduced.addEventListener('change', event => {
    reduceMotion = event.matches
    if (reduceMotion) { reveal(true); stopWorker() }
    else schedule()
  })
  const observer = new IntersectionObserver(([entry]) => {
    // "Enter site" scrolls exactly to the bottom edge of the storm. At that
    // boundary isIntersecting can still be true with zero visible pixels.
    inView = entry.intersectionRatio >= .01
    // Re-enable the normal browser scrollbar below the full-bleed opening.
    document.documentElement.classList.toggle('cinema',inView)
    resized = true
    schedule()
  }, {threshold:.01})
  observer.observe(storm)
})()
