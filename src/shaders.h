#pragma once
namespace shaders {
constexpr auto vertex = R"(#version 330 core
layout(location=0) in vec3 position;
layout(location=1) in vec3 uvw;
layout(location=2) in vec2 light;
uniform mat4 vp, sun;
out vec3 uv;
out vec3 shadowPos;
out vec3 worldPos;
out vec2 lighting;
void main(){
    gl_Position=vp*vec4(position,1);
    worldPos=position;
    shadowPos=(sun*vec4(position,1)).xyz*.5+.5;
    uv=uvw;lighting=light;
})";
constexpr auto depth = R"(#version 330 core
in vec3 uv;
uniform sampler2DArray atlas, decals;
void main(){if((uv.z<0.?texture(decals,vec3(uv.xy,-uv.z-1.)):texture(atlas,uv)).a<.45)discard;}
)";
constexpr auto shadow = R"(
uniform sampler2DShadow shadowMap;
uniform bool lit;
float occlusion(vec3 p) {
    if(!lit || any(lessThan(p,vec3(0)))||any(greaterThan(p,vec3(1))))return 0.;
    float sum=0.;
    for(int y=-1;y<2;y++)for(int x=-1;x<2;x++)
        sum+=texture(shadowMap,p+vec3(vec2(x,y)/2048.,-.00018));
    return 1.-sum/9.;
}
)";
const QByteArray fragment = QByteArray("#version 330 core\n") + shadow + R"(
in vec3 uv;
in vec3 shadowPos;
in vec3 worldPos;
in vec2 lighting;
uniform sampler2DArray atlas, decals;
uniform bool night;
uniform vec4 lamps[32];
uniform int lampCount;
uniform int previewMode;
uniform float previewOpacity;
uniform vec2 reticle;
out vec4 color;
void main(){
    vec4 c=uv.z<0.?texture(decals,vec3(uv.xy,-uv.z-1.)):texture(atlas,uv);
    if(c.a<.08)discard;
    float dark=occlusion(shadowPos)*lighting.g;
    vec3 rgb=c.rgb*lighting.x*mix(vec3(1.09,1.065,1.02),vec3(.69,.75,.86),dark);
    if(night && lighting.g>0.){
        float glow = 0.;
        for(int i=0;i<lampCount;++i){
            float distanceToLight = length(worldPos-lamps[i].xyz);
            glow=max(glow,clamp((lamps[i].w-distanceToLight*1.6)/15.,0.,1.));
        }
        rgb=c.rgb*lighting.x*(vec3(.27,.36,.56)+vec3(1.08,.72,.30)*glow*glow);
    }
    rgb=mix(vec3(dot(rgb,vec3(.22,.7,.08))),rgb,1.12);
    if(previewMode!=0){
        vec3 tint=previewMode==2 ? vec3(1.,.26,.19) : vec3(.32,1.,.77);
        // Keep the underlying hit visible through a close first-person preview.
        float aim = previewMode==3 ?
            mix(.20,1.,smoothstep(.012,.28,length(gl_FragCoord.xy-reticle)/reticle.y)) : 1.;
        float coverage=max(.4,sqrt(c.a));
        color=vec4(mix(rgb,tint,previewMode==2 ? .46 : .17),.63*previewOpacity*aim*coverage);
    }else color=vec4(rgb,c.a);
})";
constexpr auto quad = R"(#version 330 core
out vec2 coord;
void main(){
    coord=vec2((gl_VertexID<<1)&2,gl_VertexID&2)*2.-1.;
    gl_Position=vec4(coord,0,1);
})";
const QByteArray floor = QByteArray("#version 330 core\n") + shadow + R"(
in vec2 coord;
uniform mat4 sun;
uniform bool grid,ortho,mirrorX,mirrorZ,night,playing;
uniform vec2 mirror;
uniform int planeAxis;
uniform float planeDepth,scale,aspect,halfSpan,gridRange,gridSpacing;
uniform vec3 center,eye,forward,right,up;
out vec4 color;
vec2 localCoords(vec3 p) {
    return planeAxis==0 ? p.zy : planeAxis==1 ? p.xz : p.xy;
}
float lines(vec2 p) {
    vec2 d=abs(fract(p-.5)-.5)/max(fwidth(p),vec2(.0001));
    return 1.-min(min(d.x,d.y),1.);
}
float cloudCell(vec2 p) {
    vec3 q=fract(vec3(floor(p).xyx)*vec3(.1031,.1030,.0973));
    q+=dot(q,q.yzx+33.33);
    return fract((q.x+q.y)*q.z);
}
vec3 landscape(vec3 dir,float t) {
    vec3 horizon=night ? vec3(.19,.254,.39) : vec3(.83,.90,.93);
    vec3 zenith=night ? vec3(.035,.06,.142) : vec3(.21,.56,.87);
    vec3 sky=mix(horizon,zenith,smoothstep(.0,.83,dir.y));
    if(dir.y>.01){
        vec2 uv=dir.xz/dir.y*vec2(4.,8.)+eye.xz*.03;
        float clouds=cloudCell(uv)*.25+cloudCell(uv*.5)*.4+cloudCell(uv*.21)*.35;
        float sun=max(0.,dot(dir,normalize(vec3(-.55,1.,.48))));
        sky=mix(sky,night ? vec3(.32,.43,.58) : vec3(1.,.99,.95),
                smoothstep(.54,.83,clouds)*smoothstep(.04,.4,dir.y)*.65);
        sky+=vec3(1.,.94,.76)*(.55*pow(sun,60.)+.6*smoothstep(.998,.999,sun));
    }
    if(!grid || t<0.)
        return mix(sky,zenith*.58,smoothstep(0.,.85,-dir.y));
    vec3 p=eye+dir*t;
    vec2 uv=p.xz;
    vec3 ground=night ? vec3(.118,.17,.225) : vec3(.418,.57,.566);
    float fade=(1.-smoothstep(6.,38.,t))*smoothstep(.0,.17,-dir.y);
    ground+=vec3(.16,.19,.2)*(lines(uv)*.75+lines(uv/8.))*fade;
    ground*=1.-.36*occlusion((sun*vec4(p,1.)).xyz*.5+.5);
    return mix(ground,horizon,smoothstep(4.,64.,t));
}
void main(){
    vec3 offset=halfSpan*(right*coord.x*aspect+up*coord.y);
    vec3 pos=ortho ? eye+offset*scale : eye;
    vec3 dir=ortho ? forward : normalize(forward+offset);
    float slope=dir[planeAxis];
    float t=abs(slope)>=.001 ? (planeDepth-pos[planeAxis])/slope : -1.;
    if(playing){
        color=vec4(landscape(dir,t),1.);
        return;
    }
    vec3 bg=mix(vec3(.137,.157,.194),vec3(.243,.28,.333),1.-smoothstep(.0,1.62,length(coord*vec2(.79,1.)+vec2(0,.15))));
    if(night)bg*=vec3(.28,.37,.57);
    if(t>=0. && t*dot(dir,forward)<=scale*12.+(ortho ? 1000. : 3000.)){
        vec3 p=pos+dir*t;
        vec2 uv=localCoords(p);
        float dist=length(localCoords(center)-uv)/gridRange;
        float fade=(1.-smoothstep(.15,1.18,dist))*smoothstep(.0,.22,abs(slope));
        if(grid) {
            vec2 q=uv/gridSpacing;
            bg+=vec3(.079,.088,.106)*(lines(q)*.65+lines(q/8.)*.8)*fade;
            vec2 axis=1.-smoothstep(vec2(.25),vec2(1.35),abs(uv)/max(fwidth(uv),vec2(.0001)));
            vec3 x=vec3(.93,.38,.38),y=vec3(.52,.84,.59),z=vec3(.32,.54,.91);
            bg=mix(bg,planeAxis==1 ? z : y,axis.x*fade*.75);
            bg=mix(bg,planeAxis==0 ? z : x,axis.y*fade*.65);
            vec2 guide=1.-smoothstep(vec2(.4),vec2(1.5),abs(p.xz-mirror)/max(fwidth(p.xz),vec2(.0001)));
            if(mirrorX && planeAxis!=0)
                bg=mix(bg,vec3(.39,.92,.75),guide.x*fade*.9);
            if(mirrorZ && planeAxis!=2)
                bg=mix(bg,vec3(.39,.92,.75),guide.y*fade*.9);
        }
        if(planeAxis==1){
            vec3 sp=(sun*vec4(p,1)).xyz*.5+.5;
            bg*=1.-.42*occlusion(sp);
        }
    }
    color=vec4(bg,1);
})";
} // namespace shaders
