#version 330 core
uniform vec4 u[20];
#define size u[0].xy
#define width u[0].z
#define dash u[0].w
#define bias u[1].w
#define light u[1].xyz
#define pass int(u[19].x)
#define material int(u[19].y)
vec3 ink(int index){return u[2+index].rgb;}
in vec3 rgb;
flat in vec2 origin, axis;
flat in float span, radius;
flat in int chosen, cap;
out vec4 color;
void main(){
    vec2 p=gl_FragCoord.xy;
    float f=1.;
    if(pass!=0){
        float d=clamp(dot(p-origin,axis),0.,span);
        if(distance(p,origin+d*axis)>radius)discard;
        if(pass==3 && mod(d/dash,2.)>=1.)discard;
    }else if(chosen==2 && fract((p.x+p.y)/dash)<0.18) f=0.77;
    bool preview=pass==0 && material!=0;
    vec2 d=abs(mod(p/dash,5.)-2.5);
    bool mark=preview && ((d.x<0.82 && d.y<0.16)||(material==1 && d.y<0.82 && d.x<0.16));
    bool removal=pass==0 && material==2 && fract((p.x+p.y)/dash)<0.21;
    vec3 fill=rgb*f;
    if(cap==1){
        float pitch=1.25*dash;
        float phase=fract((p.x-p.y)*0.70710678/pitch+0.5);
        float coverage=clamp(0.5+0.04*pitch-abs(phase-0.5)*pitch,0.,1.);
        vec3 dark=min(ink(0),ink(4));
        if(!preview && chosen==0)fill=mix(max(ink(0),ink(4)),dark,0.09);
        fill=mix(fill,dark,0.72*coverage);
    }
    color=vec4(mark||removal?ink(4):fill,preview&&!mark?0.55:1.);
}
