precision highp float;
precision highp sampler3D;
uniform vec2 uResolution;
uniform float uTime, uReveal;
uniform sampler3D uVolume;
#ifdef COMPOSITE
uniform sampler2D uClouds;
#endif
out vec4 fragColor;
// Both passes share the same camera, lighting and simulation clock.
float sq(float a){return a*a;}
mat2 rot(float a){float c=cos(a),s=sin(a);return mat2(c,s,-s,c);}
float hash(vec2 p) {
    vec3 p3=fract(vec3(p.xyx)*vec3(.1031,.103,.0973));
    p3+=dot(p3,p3.yzx+33.33);
    return fract((p3.x+p3.y)*p3.z);
}
vec4 weather(vec3 p){return textureLod(uVolume,p,0.);}
float fb(vec3 p){return (weather(p).r-.5)*3.95;}
float billow(vec4 v){return dot(v.ba-vec2(.48),vec2(1.72,.84));}
float t, lift, pulse, boltTime;
const vec3 axis=vec3(.14,0.,6.55);
float portrait;
// Kilometres in world space, Y up. Shear and wrap the ambient layer
// around a compact rising core. Each height rotates at a different speed.
float density(vec3 world) {
    vec3 p=world-axis;
    p.y-=lift;
    p.x-=.19*(p.y-1.);
    p.z+=.07*(p.y-1.);
    p.x*=.79;
    float radius=length(p.xz);
    float core=1.-smoothstep(1.,3.22,radius);
    vec3 q=p;
    // Bound the differential shear so the texture stays billowy even when
    // the tab is left running for hours. The bulk rotation never stops.
    float shear=18.*(1.-exp(-t/18.));
    float spin=.034*t+(.055*core-.015)*shear;
    q.xz=rot(.28*radius-.12*p.y-spin)*p.xz;
    q.y-=.045*t+(.075*core-.02)*shear;
    vec4 a=weather(q*vec3(.112,.133,.112)+.75);
    float w=(a.r-.5)*3.8;
    float r=radius+.23*w+.15*billow(a);
    float lobe=sin(r*4.+.3*w);
    float base=3.47 - .133*(r-4.) +.27*lobe;
    base-=.92*exp(-sq((r-3.05)*1.3))+.63*exp(-sq((r-4.26)*1.9));
    base+=.19*sin(p.z*.75+.8)-.08*p.x;
    float apron=1.-smoothstep(0.,1.75,abs(p.z+.26)+abs(p.x+.99)*.41);
    float shelf=min(base,1.28+1.71*max(0.,r-1.50)+p.x*.10-.134*apron);
    shelf-=.12*exp(-sq((r-1.53)*2.6))*(.5+.5*sin(p.z*3.+p.x*2.+.2*t));
    float f=.16*sin(radius*5.5-p.y*4.)+.23*sin(radius*3.1-p.y*4.6);
    // Fine scud peels off the turbulent underside, pulled up into the center.
    q.y+=.24*r;
    q.y+=.09*sin(1.9*p.x+2.3*p.z+.27*t);
    q.xz+=.21*vec2(w,billow(a));
    vec4 b=weather(q*vec3(.255,.56,.255)+.25);
    vec4 c=weather(q*vec3(.78,1.49,.78)+.08*w);
    #if ECONOMY
        vec4 e=vec4(.49);
    #else
        vec4 e=weather(q*vec3(2.44,4.,2.44)+.075*billow(c));
    #endif
    float rough=.32*w+.26*billow(b)+.16*(b.r-.5)*4.+.131*billow(c)+.10*(c.r-.5)*4.+.079*billow(e)+.046*(e.r-.5)*4.;
    float s=p.y-shelf+rough*(1.-.10*core)+f*(.77-.49*core);
    s+=.21*(a.g-.5)+.11*billow(c)*core;
    return smoothstep(-.17,.54,s);
}
// Several transmittance taps approximate the two visible paths to the sky.
// The lightning scatter is local to the precipitation side of the storm.
vec3 luminanceAt(vec3 p,float d) {
    vec3 sd=normalize(vec3(.92,-.16,.46));
    vec3 ice=normalize(vec3(-.84,-.16,.41));
    #if ECONOMY
        float warm=.22*density(p+sd*.19)+.73*density(p+sd*.68)+1.18*density(p+sd*1.58);
        float cold=.31*density(p+ice*.23)+1.32*density(p+ice*1.02);
    #else
        float warm=.04*d+.18*density(p+sd*.12)+.33*density(p+sd*.34)+.66*density(p+sd*.8)+1.24*density(p+sd*1.66);
        float cold=.195*density(p+ice*.135)+.47*density(p+ice*.46)+1.36*density(p+ice*1.23);
    #endif
    float h=p.y-lift;
    float rim=smoothstep(-.2,3.3,p.x);
    float l=smoothstep(.8,2.43,h);
    vec3 c=vec3(.032,.057,.09)*(.94-.41*d);
    float light=exp(-sq((p.z-6.35)*.51)-sq((p.x+3.2)*.57));
    c+=vec3(.337,.523,.65)*(.17+.34*l+light*pulse)*(.17*exp(-cold)+.85*exp(-4.2*cold));
    c+=mix(vec3(.48,.617,.711),vec3(1.,.806,.60),rim)*(.16+.32*l+.45*rim)*(.15*exp(-warm)+.88*exp(-4.*warm));
    c+=vec3(.134,.18,.30)*light*pulse;
    return c*(.76+.24*l)+vec3(.15,.25,.3)*exp(-sq((p.z-7.6)*.67)-sq((p.x+3.)*.42));
}
float n1(float x);
// The rain shaft lies beyond the dry base. Streaks slant with the outflow.
vec3 atmosphere(vec3 rd) {
    float u=rd.x/rd.z,v=rd.y/rd.z;
    float g=exp(-sq((u-.59+.36*portrait)*2.4)-sq((v+.022)*4.8));
    float a=fb(rd*vec3(.75,1.8,.66)+.08);
    float b=fb(rd*vec3(1.4,3.,1.)-.17+.05*a);
    float mist=exp(-abs(v)*11.);
    vec3 c=mix(vec3(.143,.225,.298),vec3(.76,.909,.96),exp(-sq(v*4.8)));
    c=mix(c,vec3(1.45,.89,.50),g);
    c+=.071*a+.040*b+.05*mist;
    vec3 rain=vec3(u+.29*v-.007*t+.028*v*sin(u*12.)+.009*a,v,0.);
    float streak=.36*fb(rain*vec3(1.,.13,.1))+.19*fb(rain*vec3(4.,.52,.1)+.14)+.13*fb(rain*vec3(11.,.77,.1)-.13)+.085*fb(rain*vec3(27.,1.32,.1));
    float air=1.-smoothstep(-.76,.035,u+.23*v+.099*streak+.077*sin(.075*t)-.064*portrait);
    float scattered=.22*exp(-sq((u+.58)*4.2)-sq((v-.22)*6.));
    c=mix(c,vec3(.076,.16,.226)+streak*.060+vec3(.64,.85,1.)*scattered,air*.93);
    c+=air*(.086*a+.048*b)*smoothstep(.02,.35,v);
    vec3 cloud=vec3(u*1.46,v*8.8,.119);
    float far=fb(cloud*.87)+.5*billow(weather(cloud*1.67))+.35*fb(cloud*2.88);
    float haze=(1.-smoothstep(.0,.09,abs(.086+.035*u-v+.024*far)));
    c=mix(c,vec3(.15,.21,.27)+g*vec3(.6,.39,.24),.48*haze*(1.-air));
    c+=vec3(.31,.145,.022)*g*exp(-sq((v-.019)*25.));
    c+=vec3(.78,.57,.36)*exp(-sq((v-.022)*58.)-sq((u-.57+.39*portrait)*16.));
    // Diffuse backlight and a slender fork below the cloud deck.
    float boltX=mix(-.57,-.191,portrait)+.067*sin(floor(boltTime)*17.67);
    vec2 gap=vec2(u-boltX,v-.255);
    c+=vec3(.43,.57,.79)*pulse*exp(-dot(gap,gap)*19.);
    if(pulse>.01 && abs(gap.x)<.23 && v>0.){
        float n=v*6.+37.*floor(boltTime);
        float dx=gap.x+.047*n1(n)+.022*n1(n*4.)+.013*n1(n*9.)+.0045*n1(n*25.)+.0017*n1(n*67.);
        float fork=gap.x-.29*(.179-v)+.03*n1(n*1.6)+.013*n1(n*7.)+.009*n1(n*18.);
        float path=exp(-abs(dx)*570.)+.23*exp(-abs(dx)*94.);
        path+=.37*exp(-abs(fork)*705.)*smoothstep(.06,.18,v)*(1.-smoothstep(.174,.18,v));
        c+=vec3(.72,.87,1.2)*path*pulse*pulse*1.47*smoothstep(.0,.09,v);
    }
    return c;
}
float rnd(float x) {return hash(vec2(x,9.43));}
float n1(float x){
    float j=floor(x);
    return mix(rnd(j),rnd(j+1.),smoothstep(0.,1.,fract(x)))-.5;
}
float hills(float u){
    return n1(u*4.)*.011+n1(u*12.)*.007+n1(u*29.)*.004+n1(u*83.)*.0014;
}
float trees(float u){
    return .0035+(.6+n1(u*20.))*(.006+.009*n1(u*69.)+.007*n1(u*125.)+.006*n1(u*322.)+.005*n1(u*841.));
}
float field(vec2 uv){return fb(vec3(uv,.274));}
// Power poles and sagging wire, spaced in perspective along the highway.
float poles(vec2 q, float px){
    float closest=1.;
    float x0=1.49-.83*portrait;
    for(int i=0;i<14;i++){
        float scale=1./(1.+float(i)*.59);
        float x=x0*scale;
        float h=x*(.218+.127*portrait);
        float dx=abs(q.x-x-q.y*.065);
        float pole=max(dx-.010*h,max(q.y-h,-.18*h-q.y));
        float bar=max(dx-.13*h,abs(q.y-.906*h)-.007*h);
        float pin=max(abs(dx-.103*h)-.008*h,abs(q.y-.927*h)-.025*h);
        closest=min(closest,min(min(pole,bar),pin));
        if(q.x<x*1.066 && q.x>x0/(1.+float(i+1)*.59)*.94) {
            float prev=x0/(1.+float(i+1)*.59);
            for(int j=-1;j<=1;j+=2) {
                float off=1.+(float(j)*.103+.061)*(.218+.127*portrait);
                float s=(q.x/off-prev)/(x-prev);
                float dy=abs(q.y-.945*(.218+.127*portrait)*q.x/off+.24*h*scale*s*(1.-s));
                closest=min(closest,max(dy-.00062*scale,max(-s,s-1.)));
            }
        }
    }
    return (1.-smoothstep(-px*.8,px*.8,closest))*smoothstep(.051,.196,q.x);
}
vec3 land(vec3 rgb, vec3 rd){
    float u=rd.x/rd.z, v=rd.y/rd.z;
    if(v>.38)return rgb;
    float px=(1.08+.69*portrait)/uResolution.y;
    float noise=hash(gl_FragCoord.xy);
    float edge=hills(u);
    float sunbeam=exp(-sq((u-.67+.26*portrait)*2.48));
    vec3 ember=vec3(1.,.558,.168)*sunbeam;
    vec3 dusk=vec3(.069,.103,.135)+vec3(.21,.053,.012)*sunbeam;
    float ridge=.012+.85*hills(u-.32)+.32*trees(u-.2);
    rgb=mix(rgb,dusk+vec3(.21,.264,.27)+ember*.47,smoothstep(-px,px,ridge-v));
    ridge=.006+.7*hills(u+.85)+.62*trees(u+2.);
    rgb=mix(rgb,dusk+vec3(.068,.104,.104)+ember*.22,smoothstep(-px,px,ridge-v));
    ridge=.002+edge+trees(u);
    vec3 line=vec3(.035,.050,.062)+ember*.094;
    float barns=0.;
    for(int i=0;i<6;i++){
        float x=float(i)*.341-1.02+.065*rnd(float(i));
        float roof=.008-abs(u-x)*.51;
        float points=abs(u-x-.02);
        float cap=.012-smoothstep(0.,.005,points)*.0018-step(.005,points);
        barns=max(barns,min(max(cap,roof),.016)+hills(x)+.003);
    }
    ridge=max(ridge,barns);
    rgb=mix(rgb,line,smoothstep(-px,px,ridge-v));
    // The field and the rain-slick two-lane road share a vanishing point.
    float center=.049-.047*portrait;
    if(v<.004){
        float y=max(.00001,.002-v);

        float x=(u-center)/y*(1.+portrait*.59);
        float road=abs(x+.16+.078*sin(y*18.));
        float soil=field(vec2(u*19.,29.*v))*.33+field(vec2(u*45.,83.*v))*.18+noise*.54;
        float rut=field(vec2(x*.83,sqrt(y)*4.))+.72*field(vec2(x*2.,y*19.))+.54*soil;
        float glare=exp(-sq((x-.38+.06*rut)*1.57));
        float shine=.77+.20*rut+.12*soil;
        vec3 lane=(vec3(.102,.156,.181)+vec3(.194,.16,.112)*glare)*shine;
        lane*=.83+.17*sin(x*14.+.34*rut);
        float divider=abs(road-.017);
        float marks=1.-smoothstep(.009,.015+px/y,divider);
        lane+=marks*vec3(.29,.21,.113)*shine*smoothstep(.1,.25,fract(.125/y))*smoothstep(.004,.025,y);
        lane+=vec3(.37,.314,.24)*(1.-smoothstep(.007,.058+px/y,abs(road-1.74)))*shine;
        vec3 turf=vec3(.054,.073,.067)*(.76+.42*soil+1.2*sunbeam);
        turf+=vec3(.13,.087,.036)*sunbeam*(soil*.45+.32);
        turf*=.76+.25*field(vec2(u*1.6,126.*v))+.13*soil;
        turf+=(.13+.06*noise)*vec3(.47,.28,.15)*exp(-y*44.)*(.51+sunbeam);
        float roadMask=1.-smoothstep(1.87,2.04+px/y,road+soil*.14);
        vec3 ground=mix(turf,lane,roadMask);
        ground*=1.-smoothstep(.096,.35,y)*.91;
        rgb=mix(rgb,ground,smoothstep(-px,px,.001-v+min(edge,.002)));
    }
    float post=u>center ? poles(vec2(u-center,v),px) : 0.;
    return mix(rgb,vec3(.022,.032,.045)+ember*.022,post);
}
// Front-to-back Beer–Lambert integration. Skip the clear air underneath,
// stop when transmittance drops below one percent and shorten overhead rays.
vec4 march(vec3 rd){
    vec3 origin=vec3(0.,.03,-uReveal*1.24-portrait*1.73);
    float minD=max(1.35,(.17+lift)/max(rd.y,.01));
    float maxD=min(11.8,(4.9+lift)/max(rd.y,.01));
    if(minD>=maxD)return vec4(0.,0.,0.,1.);
    vec3 col=vec3(0.);
    float transmission=1.;
    float stepSize=(maxD-minD)/float(STEPS);
    float jitter=fract(52.982*fract(dot(gl_FragCoord.xy,vec2(.06711056,.00583715))));
    float dist=minD+stepSize*mix(.5,jitter,.68);
    for(int i=0;i<STEPS;i++) {
        vec3 pos=origin+dist*rd;
        float d=density(pos);
        if(d>.003){
            float alpha=1.-exp(-d*stepSize*7.2);
            vec3 radiance=luminanceAt(pos,d);
            col+=transmission*alpha*radiance;
            transmission*=1.-alpha;
            if(transmission<.009)break;
        }
        dist+=stepSize;
    }
    return vec4(col,transmission);
}
void main(){
    t=uTime;
    float aspect=uResolution.x/uResolution.y;
    portrait=1.-smoothstep(.53,1.46,aspect);
    lift=uReveal*1.78;
    boltTime=(t+9.35)/11.55;
    float flash=fract(boltTime)*11.55;
    #if LIGHTNING
    pulse=exp(-sq((flash-.33)/.123))+.35*exp(-sq((flash-.67)/.259));
    pulse*=1.-.46*uReveal;
    #else
    pulse=0.;
    #endif
    vec2 uv=(gl_FragCoord.xy-.5*uResolution)/uResolution.y;
    float push=1.-exp(-.32*t);
    float fov=mix(1.035-.065*push,1.19,uReveal)+.50*portrait;
    // Ease up from the road. Limit the field of view on ultrawide displays.
    float yawScale=min(1.,2.5/aspect);
    uv.x*=yawScale;
    vec3 rd=normalize(vec3(uv*fov,1.));
    rd.yz=rot(-atan((.372-.012*uReveal-.041*portrait)*fov))*rd.yz;
    #ifndef COMPOSITE
    // Premultiplied light and the fraction of sky still visible behind it.
    fragColor=march(rd);
    #else
    // Only the soft volume is resampled. Preserve subpixel lightning, the
    // horizon and foreground against the moving sky at full output density.
    vec4 cloud=texture(uClouds,gl_FragCoord.xy/uResolution);
    vec3 rgb=cloud.rgb;
    // Skip the distant rain and lightning where the road or opaque cloud
    // hides the sky. Keep the full transition band around the horizon.
    if (rd.y>-.03) rgb+=cloud.a*atmosphere(rd);
    rgb=land(rgb,rd);
    rgb*=1.-.49*min(1.,dot(uv,uv));
    rgb=rgb*vec3(.974,1.024,1.042)+vec3(.004,.009,.014);
    rgb+=.017*(hash(gl_FragCoord.yx)-.5);
    fragColor=vec4(rgb,1.);
    #endif
}
