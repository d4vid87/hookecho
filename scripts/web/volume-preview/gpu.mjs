// The same lattice and camera as the CPU fallback. No readback of a full
// frame for picking. The CPU traces just the requested ray on demand.
const fragment = `#version 300 es
precision highp float;
precision highp sampler3D;
uniform sampler3D grid;
uniform sampler2D palette;
uniform vec3 eye,right,up,forward,light;
uniform vec4 screen;
uniform float contrast,stepSize,layerAlpha;
uniform bool iso;
out vec4 pixel;
const vec3 limit=vec3(160.,160.,36.);
const vec3 inc=1./(limit+1.);
float f(vec3 uv){return texture(grid,uv).r*2.5;}
void main() {
  vec2 p=(gl_FragCoord.xy-screen.xy)*screen.zw;
  vec3 ray=forward+p.x*right+p.y*up;
  vec3 inv=1./mix(ray,vec3(1e-8),lessThan(abs(ray),vec3(1e-8)));
  vec3 a=-eye*inv, b=(limit-eye)*inv;
  vec3 lo=min(a,b),hi=max(a,b);
  float start=max(0.,max(lo.x,max(lo.y,lo.z))),end=min(hi.x,min(hi.y,hi.z));
  vec4 outColor=vec4(0.);
  float prev=0.;
  for(float t=start;t<end;t+=stepSize){
    vec3 uv=(eye+t*ray+0.5)*inc;
    vec4 cell=texture(grid,uv);
    float val=cell.r*2.5;
    if(val<(iso?0.30:0.20)){prev=val;continue;}
    if(iso && val>prev)uv-=ray*inc*stepSize*((val-0.30)/(val-prev));
    prev=val;
    float tone=cell.g/max(cell.r,0.00001);
    vec4 rgba=texture(palette,vec2(tone,0.5));
    float alpha=iso?1.:1.-exp(-stepSize*rgba.a*(val-0.2)*3.8);
    if(alpha<0.0005)continue;
    vec3 n=vec3(f(uv-vec3(inc.x,0,0))-f(uv+vec3(inc.x,0,0)),
      f(uv-vec3(0,inc.y,0))-f(uv+vec3(0,inc.y,0)),
      f(uv-vec3(0,0,inc.z))-f(uv+vec3(0,0,inc.z)));
    n.z*=length(vec2(forward.z,up.z));
    float lambert=max(0.,dot(n,light)*inversesqrt(0.0001+dot(n,n)));
    float shade=max(.13,1.+contrast*(lambert*.42-.60));
    outColor+=vec4(rgba.rgb*shade,1.)*alpha*(1.-outColor.a);
    if(outColor.a>.988)break;
  }
  pixel=outColor*layerAlpha;
}`;

function init() {
  const canvas = document.createElement('canvas');
  const gl = canvas.getContext('webgl2', {
    alpha: true,
    antialias: false,
    depth: false,
    stencil: false,
    premultipliedAlpha: true,
  });
  if (!gl) return null;
  const program = gl.createProgram();
  function compile(type, text) {
    const shader = gl.createShader(type);
    gl.shaderSource(shader, text);
    gl.compileShader(shader);
    if (!gl.getShaderParameter(shader, gl.COMPILE_STATUS)) throw Error(gl.getShaderInfoLog(shader));
    gl.attachShader(program, shader);
    gl.deleteShader(shader);
  }
  compile(
    gl.VERTEX_SHADER,
    `#version 300 es
    void main(){
      gl_Position=vec4(gl_VertexID==1?3.:-1.,gl_VertexID==2?3.:-1.,0.,1.);
    }`,
  );
  compile(gl.FRAGMENT_SHADER, fragment);
  gl.linkProgram(program);
  if (!gl.getProgramParameter(program, gl.LINK_STATUS)) throw Error(gl.getProgramInfoLog(program));
  gl.useProgram(program);
  const uniform = (name) => gl.getUniformLocation(program, name);
  gl.uniform1i(uniform('grid'), 0);
  gl.uniform1i(uniform('palette'), 1);
  const texture = (type) => {
    const tex = gl.createTexture();
    gl.bindTexture(type, tex);
    for (const p of [gl.TEXTURE_MIN_FILTER, gl.TEXTURE_MAG_FILTER]) gl.texParameteri(type, p, gl.LINEAR);
    for (const p of [gl.TEXTURE_WRAP_S, gl.TEXTURE_WRAP_T, gl.TEXTURE_WRAP_R])
      gl.texParameteri(type, p, gl.CLAMP_TO_EDGE);
    return tex;
  };
  const layers = [texture(gl.TEXTURE_3D), texture(gl.TEXTURE_3D)];
  gl.activeTexture(gl.TEXTURE1);
  texture(gl.TEXTURE_2D);
  const colors = new Uint8Array(1024 * 4);
  const current = [];
  gl.enable(gl.BLEND);
  gl.blendFunc(gl.ONE, gl.ONE_MINUS_SRC_ALPHA);
  return (cache, cam, width, height, lookup, state, fast, domain) => {
    if (gl.isContextLost()) return null;
    if (canvas.width !== width) canvas.width = width;
    if (canvas.height !== height) canvas.height = height;
    gl.viewport(0, 0, width, height);
    gl.clear(gl.COLOR_BUFFER_BIT);
    const { c, s, u, v, scale, k, distance: D, w, h, x, y, z } = cam;
    gl.uniform3f(
      uniform('eye'),
      80 + 2 * (x - s * u * D),
      80 + 2 * (y - c * u * D),
      2 * (z + (v * D) / scale),
    );
    gl.uniform3f(uniform('right'), c, -s, 0);
    gl.uniform3f(uniform('up'), s * v, c * v, u / scale);
    gl.uniform3f(uniform('forward'), s * u, c * u, -v / scale);
    gl.uniform4f(
      uniform('screen'),
      width / 2,
      height * (0.5 + 6 / h),
      w / width / (k * D),
      h / height / (k * D),
    );
    const az = ((state.azimuth ?? -42) * Math.PI) / 180,
      alt = ((state.elevation ?? 48) * Math.PI) / 180;
    const right = Math.sin(az) * Math.cos(alt),
      up = Math.sin(alt),
      front = Math.cos(az) * Math.cos(alt);
    gl.uniform3f(
      uniform('light'),
      c * right + s * (up * v - front * u),
      -s * right + c * (up * v - front * u),
      up * u + front * v,
    );
    gl.uniform1f(uniform('contrast'), state.light ?? 1);
    gl.uniform1f(uniform('stepSize'), fast ? 1.1 : 0.5);
    const [low, high] = domain;
    for (const index of cache.outer ? [1, 0] : [0]) {
      const grid = index ? cache.outer : cache.core;
      gl.activeTexture(gl.TEXTURE0);
      gl.bindTexture(gl.TEXTURE_3D, layers[index]);
      if (current[index] !== grid) {
        // RG16F avoids quantization stripes in dark gradients. Upload floats.
        const values = new Float32Array(grid.field.length * 2);
        for (let i = 0; i < grid.field.length; i++) {
          const mass = grid.field[i] / 2.5;
          values[2 * i] = mass;
          values[2 * i + 1] = mass * Math.min(1, Math.max(0, (grid.strength[i] - low) / (high - low)));
        }
        gl.texImage3D(gl.TEXTURE_3D, 0, gl.RG16F, grid.n, grid.n, grid.nz, 0, gl.RG, gl.FLOAT, values);
        current[index] = grid;
      }
      gl.uniform1f(uniform('layerAlpha'), index ? (state.opacity ?? 0.3) : 1);
      gl.uniform1i(uniform('iso'), !index && state.iso ? 1 : 0);
      for (let q = 0; q < 1024; q++) {
        const value = low + ((high - low) * q) / 1023;
        colors.set(lookup(value), 4 * q);
        colors[q * 4 + 3] = Math.round(255 * (index ? 0.075 : (state.curve?.(value) ?? 1)));
      }
      gl.activeTexture(gl.TEXTURE1);
      gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, 1024, 1, 0, gl.RGBA, gl.UNSIGNED_BYTE, colors);
      gl.drawArrays(gl.TRIANGLES, 0, 3);
    }
    if (!cache.outer) current[1] = null;
    if (gl.getError() !== gl.NO_ERROR) throw Error('3D texture unavailable');
    return canvas;
  };
}
let gpu;
export function accelerated(...args) {
  try {
    if (gpu === undefined) gpu = init();
    return gpu?.(...args);
  } catch (e) {
    console.warn('Using software volume rendering', e);
    gpu = null;
  }
}
