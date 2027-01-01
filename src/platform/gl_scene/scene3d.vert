#version 330 core
uniform vec4 u[20];
#define size u[0].xy
#define width u[0].z
#define dash u[0].w
#define pixel u[1].w
#define light u[1].xyz
#define pass int(u[19].x)
#define material int(u[19].y)
vec3 ink(int index){return u[2+index].rgb;}
layout(location=0) in vec3 a;
layout(location=1) in vec3 b;
layout(location=2) in float state;
out vec3 rgb;
flat out vec2 origin, axis;
flat out float span, radius;
flat out int chosen, cap;
vec3 project(vec3 p) {
    if(pass==1) return vec3(p.xy,0.);
    vec4 q=vec4(p,1.);
    return vec3(dot(u[13],q),dot(u[14],q),dot(u[15],q));
}
void main(){
    vec3 p=project(a);
    cap=pass==0 && float(gl_VertexID)>=u[19].z?1:0;
    chosen=int(state);
    if(pass==0){
        // A surface gives way by as much as it drops under half a line, or the line would sink into it.
        vec2 lean=vec2(dot(u[13].xyz,b),dot(u[14].xyz,b));
        p.z+=pixel*(0.5*width+0.25)*min(8.,pixel*length(lean)/max(abs(dot(u[15].xyz,b)),1e-12));
        vec3 n=normalize(vec3(dot(u[16].xyz,b),dot(u[17].xyz,b),dot(u[18].xyz,b)));
        rgb=ink(material!=0 && chosen==0?8+material:1+chosen)*(0.65+0.52*max(0.,dot(n,light)));
    }else{
        vec3 q=project(b);
        vec2 diff=q.xy-p.xy;
        span=length(diff);
        axis=span>0.?diff/span:vec2(1.,0.);
        origin=p.xy;
        radius=width*(span==0.&&pass!=1?3.+state:0.5+0.4*state);
        float side=(gl_VertexID&1)==0?-1.:1.;
        float end=(gl_VertexID&2)==0?-1.:1.;
        p=end<0.?p:q;
        p.xy+=radius*(axis*end+vec2(-axis.y,axis.x)*side);
        p.z=clamp(p.z-0.1*pixel,-1.,1.);
        rgb=ink(pass==1?7:pass==3?8:4+chosen);
    }
    gl_Position=vec4((2.*p.xy/size-1.),p.z,1.);
}
