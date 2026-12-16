(() => {
  'use strict'
  const $ = selector => document.querySelector(selector)
  const storm = $('#storm'), skip = $('#skip'), motion = $('#motion'), sky = $('#sky')
  const reduced = matchMedia('(prefers-reduced-motion: reduce)')
  const coarse = matchMedia('(pointer: coarse)').matches
  const economy = coarse || navigator.hardwareConcurrency <= 6 || navigator.deviceMemory <= 4
  const savePower = navigator.connection?.saveData || navigator.deviceMemory <= 2 || navigator.hardwareConcurrency <= 2

  // The intro is an ordinary first viewport. It can be skipped before WebGL,
  // the noise worker or the CDN has finished. Browsers without JS see links too.
  let revealAt = null, auto, elapsed = 0, previous = 0, frame = 0
  let inView = true, paused = false, renderer = null, resized = true

  function reveal(instant = false) {
    if (revealAt !== null && !instant) return
    clearTimeout(auto)
    const focusAction = document.activeElement === skip && skip.matches(':focus-visible') && inView
    revealAt = performance.now() - (instant ? HOOKECHO.liftMs : 0)
    storm.classList.toggle('immediate', instant)
    storm.classList.add('revealed')
    if (focusAction) {
      storm.classList.add('immediate')
      $('[data-primary]').focus({preventScroll:true})
    }
  }
  function start() {
    clearTimeout(auto)
    elapsed = previous = 0
    revealAt = null
    storm.classList.remove('revealed','immediate')
    if (reduced.matches) reveal(true)
    else auto = setTimeout(() => reveal(), HOOKECHO.introMs)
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
  skip.addEventListener('click', e => reveal(e.detail === 0))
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
    window.scrollTo({top:0,behavior:'instant'})
    start()
    if (event.detail === 0) {
      const target = reduced.matches ? $('[data-primary]') : skip
      target.focus({preventScroll:true})
    } else event.currentTarget.blur()
  })
  $('#enter').addEventListener('click', event => {
    event.preventDefault()
    $('#site').focus({preventScroll:true})
    $('#site').scrollIntoView({behavior:reduced.matches ? 'instant' : 'smooth'})
  })

  // Switch between actual HookEcho views of the same archived KTLX storm.
  const screen = $('#screen'), views = document.querySelectorAll('#views button')
  views[0].dataset.image = screen.getAttribute('src')
  views[0].dataset.alt = screen.alt
  for (const button of views) button.addEventListener('click', () => {
    for (const view of views) view.setAttribute('aria-pressed', String(view === button))
    screen.src = button.dataset.image
    screen.alt = button.dataset.alt
    if (!reduced.matches) screen.animate?.([{opacity:.35},{opacity:1}],{duration:340})
    if (screen.getBoundingClientRect().top < -16) {
      screen.scrollIntoView({block:'nearest',behavior:reduced.matches ? 'instant' : 'smooth'})
    }
  })

  // A single tileable RGBA volume, generated off the UI thread. Transfer the
  // result instead of copying the 8 MiB buffer. No frame downloads or video.
  async function makeVolume() {
    const code = $('#stormVolume').textContent + '\nconst bytes = weatherTexture(); self.postMessage(bytes,[bytes.buffer])'
    const url = URL.createObjectURL(new Blob([code],{type:'text/javascript'}))
    let worker
    try {
      return await new Promise((resolve,reject) => {
        worker = new Worker(url)
        worker.onmessage = e => resolve(e.data)
        worker.onerror = reject
      })
    } finally {
      worker?.terminate()
      URL.revokeObjectURL(url)
    }
  }

  // Offline / CDN failure only. The same fragment shader runs unmodified here.
  // Draw one full-screen triangle, using the vertex index to avoid a mesh.
  function nativeStorm(gl, pixels, defines, fragment) {
    const program = gl.createProgram()
    const texture = gl.createTexture()
    function attach(type, source) {
      const shader = gl.createShader(type)
      gl.shaderSource(shader, '#version 300 es\n'+source)
      gl.compileShader(shader)
      gl.attachShader(program,shader)
      gl.deleteShader(shader)
    }
    function dispose() {
      gl.deleteTexture(texture)
      gl.useProgram(null)
      gl.deleteProgram(program)
    }
    attach(gl.VERTEX_SHADER,`
      void main() {
        gl_Position = vec4(gl_VertexID == 1 ? 3. : -1., gl_VertexID == 2 ? 3. : -1., 0., 1.);
      }`)
    const flags = Object.entries(defines).map(([name,val]) => '#define '+name+' '+val+'\n').join('')
    attach(gl.FRAGMENT_SHADER, flags+fragment)
    gl.linkProgram(program)
    if (!gl.getProgramParameter(program,gl.LINK_STATUS)) {
      const log = gl.getProgramInfoLog(program)
      dispose()
      throw new Error(log)
    }
    gl.useProgram(program)
    gl.bindTexture(gl.TEXTURE_3D,texture)
    gl.texParameteri(gl.TEXTURE_3D,gl.TEXTURE_MIN_FILTER,gl.LINEAR)
    gl.texParameteri(gl.TEXTURE_3D,gl.TEXTURE_MAG_FILTER,gl.LINEAR)
    gl.texImage3D(gl.TEXTURE_3D,0,gl.RGBA8,128,128,128,0,gl.RGBA,gl.UNSIGNED_BYTE,pixels)
    const location = name => gl.getUniformLocation(program,name)
    gl.uniform1i(location('uVolume'),0)
    const resolution = location('uResolution'), clock = location('uTime'), reveal = location('uReveal')
    return {
      size(w,h) {
        sky.width = w
        sky.height = h
        gl.viewport(0,0,w,h)
        gl.uniform2f(resolution,w,h)
      },
      draw(time,lift) {
        gl.uniform1f(clock,time)
        gl.uniform1f(reveal,lift)
        gl.drawArrays(gl.TRIANGLES,0,3)
      },
      dispose
    }
  }

  async function createStorm() {
    const gl = sky.getContext('webgl2', {
      alpha:false, antialias:false, depth:false, stencil:false,
      powerPreference:economy ? 'default' : 'high-performance'
    })
    if (!gl) return
    // Keep the opening responsive on slow networks. Late downloads cannot
    // replace a running renderer or restart the intro.
    const library = Promise.race([
      import(HOOKECHO.threeURL).catch(() => null),
      new Promise(resolve => setTimeout(() => resolve(null),1400))
    ])
    const [THREE, pixels] = await Promise.all([library,makeVolume()])
    if (reduced.matches || gl.isContextLost()) return
    const defines = {STEPS:economy ? 60 : 120, ECONOMY:economy ? 1 : 0, LIGHTNING:HOOKECHO.lightning ? 1 : 0}
    const fragmentShader = $('#stormFragment').textContent
    if (!THREE) return nativeStorm(gl,pixels,defines,fragmentShader)
    const engine = new THREE.WebGLRenderer({canvas:sky,context:gl,alpha:false,antialias:false,depth:false,stencil:false})
    const texture = new THREE.Data3DTexture(pixels,128,128,128)
    texture.format = THREE.RGBAFormat
    texture.minFilter = texture.magFilter = THREE.LinearFilter
    texture.wrapR = texture.wrapS = texture.wrapT = THREE.RepeatWrapping
    texture.unpackAlignment = 1
    texture.needsUpdate = true
    const uniforms = {
      uVolume:{value:texture}, uResolution:{value:new THREE.Vector2()},
      uTime:{value:0}, uReveal:{value:0}
    }
    const material = new THREE.RawShaderMaterial({
      glslVersion:THREE.GLSL3, uniforms, depthTest:false, depthWrite:false,
      defines,fragmentShader,
      vertexShader:'in vec3 position; void main(){ gl_Position=vec4(position.xy,0.,1.); }'
    })
    const scene = new THREE.Scene(), camera = new THREE.Camera()
    const quad = new THREE.Mesh(new THREE.PlaneGeometry(2,2),material)
    quad.frustumCulled = false
    scene.add(quad)
    let failed = false
    engine.debug.onShaderError = (gl, program, vertex, fragment) => {
      failed = true
      console.warn('Storm shader unavailable', gl.getProgramInfoLog(program), gl.getShaderInfoLog(fragment))
    }
    const result = {
      size(w,h) {
        engine.setSize(w,h,false)
        uniforms.uResolution.value.set(w,h)
      },
      draw(time,lift) {
        uniforms.uTime.value = time
        uniforms.uReveal.value = lift
        engine.render(scene,camera)
        if (failed || gl.isContextLost()) throw new Error('Storm renderer unavailable')
      },
      dispose() {
        texture.dispose()
        material.dispose()
        quad.geometry.dispose()
        engine.dispose()
      }
    }
    try {
      await engine.compileAsync(scene,camera)
      if (failed || reduced.matches || gl.isContextLost()) { result.dispose(); return }
      return result
    } catch (error) {
      result.dispose()
      throw error
    }
  }

  // Measure actual frame cadence. Only change the pixel budget between sample
  // windows, never the CSS size or the camera's aspect ratio. Aim for 60 Hz.
  const minimum = economy ? 110000 : 180000
  const maximum = economy ? 370000 : 1350000
  let budget = economy ? 210000 : 700000, samples = 0, duration = 0
  function adapt(delta) {
    if (!delta) return
    duration += delta
    if (++samples < 36 && duration < 1100) return
    const ms = duration/samples
    samples = duration = 0
    if (ms > 400 || (ms > 100 && budget === minimum)) { fallback(); return }
    const next = ms > 23 ? Math.max(minimum, Math.round(budget*.65))
               : ms < 17.9 ? Math.min(maximum, Math.round(budget*1.24)) : budget
    if (next !== budget) { budget = next; resized = true }
  }
  function schedule() {
    cancelAnimationFrame(frame)
    previous = 0
    if (renderer && inView && !document.hidden && !reduced.matches && !paused) frame = requestAnimationFrame(paint)
  }
  function paint(now) {
    const delta = previous ? now - previous : 0
    previous = now
    elapsed += Math.min(delta,100)*.001
    adapt(delta)
    if (!renderer) return
    try {
      if (resized) {
        const w = Math.max(1,storm.clientWidth), h = Math.max(1,storm.clientHeight)
        const ratio = Math.min(window.devicePixelRatio || 1,Math.sqrt(budget/(w*h)))
        renderer.size(Math.max(1,Math.round(w*ratio)),Math.max(1,Math.round(h*ratio)))
        resized = false
      }
      // Quintic easing leaves the opening and closing camera velocities at zero.
      const x = revealAt === null ? 0 : Math.min(1,Math.max(0,(now-revealAt)/Math.max(1,HOOKECHO.liftMs)))
      const lift = x*x*x*(x*(6*x-15)+10)
      renderer.draw(elapsed,lift)
      if (!sky.classList.contains('active')) {
        sky.classList.add('active')
        motion.hidden = false
      }
      frame = requestAnimationFrame(paint)
    } catch (error) { fallback(error) }
  }
  function fallback(error) {
    cancelAnimationFrame(frame)
    motion.hidden = true
    sky.classList.remove('active')
    renderer?.dispose()
    renderer = null
    if (error) console.warn('Using the storm stills.',error)
  }
  let loading = false
  async function initialize() {
    if (loading || renderer || savePower || reduced.matches) return
    loading = true
    try {
      renderer = await createStorm()
      resized = true
      schedule()
    } catch (error) { fallback(error) }
    finally { loading = false }
  }
  start()
  window.addEventListener('resize', () => { resized = true })
  // If the links are revealed by a keypress, never leave focus invisible.
  storm.addEventListener('focusin', event => {
    if (event.target !== skip && event.target.matches(':focus-visible')) storm.classList.add('immediate')
  })
  document.addEventListener('visibilitychange', schedule)
  sky.addEventListener('webglcontextlost', e => { e.preventDefault(); fallback() })
  sky.addEventListener('webglcontextrestored', initialize)
  reduced.addEventListener('change', () => {
    if (reduced.matches) { reveal(true); fallback() }
    else initialize()
  })
  const observer = new IntersectionObserver(([entry]) => {
    inView = entry.isIntersecting
    // Re-enable the normal browser scrollbar below the full-bleed opening.
    document.documentElement.classList.toggle('cinema',inView)
    resized = true
    schedule()
  })
  observer.observe(storm)
  initialize()
})()
