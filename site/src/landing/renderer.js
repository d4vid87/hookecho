/* global weatherTexture */
// Runs alongside noise.js in a dedicated worker. Keep context startup, shader
// compilation and texture generation entirely off the input and layout thread.
'use strict'
let gl, renderer, fence, busySince

async function initialize({canvas, economy, fragment, config}) {
  gl = canvas.getContext('webgl2', {
    alpha:false, antialias:false, depth:false, stencil:false,
    failIfMajorPerformanceCaveat:true, powerPreference:'default'
  })
  if (!gl) return
  // Some browsers allow a software context even with the caveat flag.
  // A single full-size raymarch there can stall the browser for seconds.
  const info = gl.getExtension('WEBGL_debug_renderer_info')
  const device = gl.getParameter(info ? info.UNMASKED_RENDERER_WEBGL : gl.RENDERER)
  if (/swiftshader|llvmpipe|softpipe|software|basic render|lavapipe|\bwarp\b/i.test(device)) return
  canvas.addEventListener('webglcontextlost', () => self.postMessage('still'))
  renderer = await createStorm(gl, economy, fragment, config)
  return renderer
}

self.onmessage = async ({data}) => {
  try {
    if (data.canvas) {
      self.postMessage(await initialize(data) ? 'ready' : 'still')
      return
    }
    // Leave at most one storm frame in the GPU queue. Never block waiting
    // for a busy device or starve the compositor of resources for the page.
    if (fence) {
      const state = gl.clientWaitSync(fence, 0, 0)
      if (state === gl.TIMEOUT_EXPIRED) {
        busySince ??= performance.now()
        return self.postMessage(performance.now()-busySince > 500 ? 'still' : 'busy')
      }
      busySince = undefined
      gl.deleteSync(fence)
      if (state === gl.WAIT_FAILED) return self.postMessage('still')
    }
    // Always initialize the resolution uniform, even on a 300 × 150 viewport
    // that already matches the canvas's default drawing buffer.
    if (!fence || data.width !== gl.canvas.width || data.height !== gl.canvas.height) {
      renderer.size(data.width, data.height)
    }
    renderer.draw(data.time, data.lift)
    fence = gl.fenceSync(gl.SYNC_GPU_COMMANDS_COMPLETE, 0)
    if (!fence || gl.isContextLost()) return self.postMessage('still')
    gl.flush()
    self.postMessage('drawn')
  } catch (error) {
    console.warn('Using the storm stills.', error)
    self.postMessage('still')
  }
}

// Offline / CDN failure only. The same fragment shader runs unmodified here.
// Draw one full-screen triangle, using the vertex index to avoid a mesh.
function nativeStorm(gl, pixels, defines, fragment) {
  const sky = gl.canvas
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

async function createStorm(gl, economy, fragmentShader, config) {
  const sky = gl.canvas
  // Keep the opening responsive on slow networks. Late downloads cannot
  // replace a running renderer or restart the intro.
  const library = Promise.race([
    import(config.threeURL).catch(() => null),
    new Promise(resolve => setTimeout(() => resolve(null),1400))
  ])
  const pixels = weatherTexture()
  const THREE = await library
  if (gl.isContextLost()) return
  const defines = {STEPS:economy ? 60 : 120, ECONOMY:economy ? 1 : 0, LIGHTNING:config.lightning ? 1 : 0}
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
    if (failed || gl.isContextLost()) { result.dispose(); return }
    return result
  } catch (error) {
    result.dispose()
    throw error
  }
}
