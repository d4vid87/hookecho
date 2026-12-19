/* exported weatherTexture */
// Build a repeatable 128³ weather texture once. R holds five scales of
// turbulence, G the large eddies, BA two scales of cellular erosion.
function weatherTexture() {
  const N = 128, size = N*N*N, rgba = new Uint8Array(4*size)
  const f = new Float32Array(size), line = new Float32Array(N)
  let state = 713957
  const rand = () => {
    state ^= state << 13; state ^= state >>> 17; state ^= state << 5
    return (state >>> 0) * (1/4294967296)
  }
  for(let n=8, amp=116; n<=N; n*=2,amp*=0.54) {
    const field = new Float32Array(n*n*n)
    for(let i=0;i<field.length;i++) field[i]=rand()-.5
    const idx = new Int32Array(N), next = new Int32Array(N)
    for(let k=0;k<N;k++) {
      const p=k*n/N, t=p-Math.floor(p)
      idx[k]=p|0; next[k]=(idx[k]+1)%n; line[k]=t*t*(3-2*t)
    }
    for(let z=0, i=0;z<N;z++) for(let y=0;y<N;y++) {
      const a = n*(idx[y]+n*idx[z]), b = n*(next[y]+n*idx[z])
      const c = n*(idx[y]+n*next[z]), d = n*(next[y]+n*next[z])
      const w0=(1-line[y])*(1-line[z]), w1=line[y]*(1-line[z])
      const w2=(1-line[y])*line[z], w3=line[y]*line[z]
      let prev=-1, left=0, right=0
      for (let x=0;x<N;x++,i++){
        const j=idx[x], h=next[x]
        if(j!==prev) {
          left=field[a+j]*w0+field[b+j]*w1+field[c+j]*w2+field[d+j]*w3
          right=field[a+h]*w0+field[b+h]*w1+field[c+h]*w2+field[d+h]*w3
          prev=j
        }
        f[i]+=amp*(left+(right-left)*line[x])
        if(n===8) rgba[4*i+1]=128+2*f[i]
      }
    }
  }
  for(let i=0;i<size;i++) rgba[4*i]=Math.max(0,Math.min(255,128+f[i]))
  for(let r=16;r>=8;r/=2) {
    f.fill(1)
    for(let k=0;k<N;k+=r) for(let j=0;j<N;j+=r) for(let i=0;i<N;i+=r) {
      const X=i+rand()*r,Y=j+rand()*r,Z=k+rand()*r
      for(let z=Math.ceil(Z-r);z<=Z+r;z++) for(let y=Math.ceil(Y-r);y<=Y+r;y++) {
        const dy=(y-Y)/r,dz=(z-Z)/r, dd=dy*dy+dz*dz
        if(dd>1) continue
        const p=(((z&127)*N)+(y&127))*N
        for(let x=Math.ceil(X-r);x<=X+r;x++) {
          const dx=(x-X)/r, v=p+(x&127)
          f[v]=Math.min(f[v],dd+dx*dx)
        }
      }
    }
    const channel=r===16?2:3
    for(let i=0;i<size;i++) rgba[4*i+channel]=255*(1-Math.sqrt(f[i]))
  }
  return rgba
}
