/* global weatherTexture */
// Runs alongside noise.js in a dedicated worker. Keep context startup, shader
// compilation and texture generation entirely off the input and layout thread.
'use strict'
let gl, renderer, fence, busySince

function initialize({canvas, economy, fragment, config}) {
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
  renderer = createStorm(gl, economy, fragment, config)
  return renderer
}

self.onmessage = ({data}) => {
  try {
    if (data.canvas) {
      self.postMessage(initialize(data) ? 'ready' : 'still')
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
    // A change in the cloud budget doesn't resize or clear the visible canvas.
    if (!fence || data.width !== gl.canvas.width || data.height !== gl.canvas.height) {
      renderer.size(data.width, data.height)
    }
    renderer.draw(data.time, data.lift, data.cloudWidth, data.cloudHeight)
    fence = gl.fenceSync(gl.SYNC_GPU_COMMANDS_COMPLETE, 0)
    if (!fence || gl.isContextLost()) return self.postMessage('still')
    gl.flush()
    self.postMessage('drawn')
  } catch (error) {
    console.warn('Using the storm still.', error)
    self.postMessage('still')
  }
}

// Only the volumetric integration needs a variable ray budget. Draw the road,
// skyline, wires and grain at display resolution even on a slow GPU.
function createStorm(gl, economy, fragment, config) {
  function program(defines) {
    const result = gl.createProgram()
    function attach(type, source) {
      const shader = gl.createShader(type)
      gl.shaderSource(shader, '#version 300 es\n'+source)
      gl.compileShader(shader)
      gl.attachShader(result,shader)
      gl.deleteShader(shader)
    }
    attach(gl.VERTEX_SHADER,`
      void main() {
        gl_Position = vec4(gl_VertexID == 1 ? 3. : -1., gl_VertexID == 2 ? 3. : -1., 0., 1.);
      }`)
    attach(gl.FRAGMENT_SHADER, defines + fragment)
    gl.linkProgram(result)
    return result
  }

  // Issue both links before generating the weather texture so the browser
  // can compile the shaders while the worker fills the 3D noise field.
  const flags = `#define STEPS ${economy ? 60 : 120}
#define ECONOMY ${economy ? 1 : 0}
#define LIGHTNING ${config.lightning ? 1 : 0}
`
  const clouds = program(flags)
  const scene = program(flags+'#define COMPOSITE\n')
  const pixels = weatherTexture()
  if (gl.isContextLost()) return
  gl.bindTexture(gl.TEXTURE_3D,gl.createTexture())
  gl.texParameteri(gl.TEXTURE_3D,gl.TEXTURE_MIN_FILTER,gl.LINEAR)
  gl.texParameteri(gl.TEXTURE_3D,gl.TEXTURE_MAG_FILTER,gl.LINEAR)
  gl.texImage3D(gl.TEXTURE_3D,0,gl.RGBA8,128,128,128,0,gl.RGBA,gl.UNSIGNED_BYTE,pixels)

  const target = gl.createFramebuffer()
  const sky = gl.createTexture()
  gl.activeTexture(gl.TEXTURE1)
  gl.bindTexture(gl.TEXTURE_2D,sky)
  gl.texParameteri(gl.TEXTURE_2D,gl.TEXTURE_MIN_FILTER,gl.LINEAR)
  gl.texParameteri(gl.TEXTURE_2D,gl.TEXTURE_MAG_FILTER,gl.LINEAR)
  gl.texParameteri(gl.TEXTURE_2D,gl.TEXTURE_WRAP_S,gl.CLAMP_TO_EDGE)
  gl.texParameteri(gl.TEXTURE_2D,gl.TEXTURE_WRAP_T,gl.CLAMP_TO_EDGE)

  function pass(program) {
    if (!gl.getProgramParameter(program,gl.LINK_STATUS)) throw new Error(gl.getProgramInfoLog(program))
    const location = name => gl.getUniformLocation(program,name)
    gl.useProgram(program)
    gl.uniform1i(location('uVolume'),0)
    if (program === scene) gl.uniform1i(location('uClouds'),1)
    const resolution = location('uResolution'), clock = location('uTime'), reveal = location('uReveal')
    return (w,h,time,lift) => {
      gl.useProgram(program)
      gl.viewport(0,0,w,h)
      gl.uniform2f(resolution,w,h)
      gl.uniform1f(clock,time)
      gl.uniform1f(reveal,lift)
      gl.drawArrays(gl.TRIANGLES,0,3)
    }
  }
  const march = pass(clouds), composite = pass(scene)
  let width, height
  return {
    size(w,h) {
      gl.canvas.width = w
      gl.canvas.height = h
    },
    draw(time,lift,w,h) {
      gl.bindFramebuffer(gl.FRAMEBUFFER,target)
      if (width !== w || height !== h) {
        gl.texImage2D(gl.TEXTURE_2D,0,gl.RGBA8,w,h,0,gl.RGBA,gl.UNSIGNED_BYTE,null)
        gl.framebufferTexture2D(gl.FRAMEBUFFER,gl.COLOR_ATTACHMENT0,gl.TEXTURE_2D,sky,0)
        if (gl.checkFramebufferStatus(gl.FRAMEBUFFER) !== gl.FRAMEBUFFER_COMPLETE) throw new Error('Storm buffer unavailable')
        width = w
        height = h
      }
      march(w,h,time,lift)
      gl.bindFramebuffer(gl.FRAMEBUFFER,null)
      composite(gl.canvas.width,gl.canvas.height,time,lift)
    }
  }
}
