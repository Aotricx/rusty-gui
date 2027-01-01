#include <metal_stdlib>
using namespace metal;

struct Vertex3 {
    float4 position [[position]];
    float3 rgb;
    float2 origin [[flat]];
    float2 axis [[flat]];
    float span [[flat]];
    float radius [[flat]];
    int chosen [[flat]];
    int cap [[flat]];
};

float3 project3(float3 p,constant float4 *u){
    if(u[19].x==1.)return float3(p.xy,0.);
    float4 q=float4(p,1.);
    return float3(dot(u[13],q),dot(u[14],q),dot(u[15],q));
}
vertex Vertex3 scene3_vertex(uint vid [[vertex_id]], uint instance [[instance_id]],
                           constant float4 *u [[buffer(0)]],
                           device const packed_float3 *vertices [[buffer(1)]],
                           device const uchar *flags [[buffer(2)]]) {
    Vertex3 v={};
    int pass=int(u[19].x),material=int(u[19].y);
    uint k=pass==0?vid:instance;
    float3 a=vertices[2*k],b=vertices[2*k+1];
    float3 p=project3(a,u);
    int state=u[19].w>0.?int(flags[k+as_type<uint>(u[16].w)]):0;
    v.chosen=state;
    if(pass==0){
        // A surface gives way by as much as it drops under half a line, or the line would sink into it.
        float pixel=u[1].w;
        float2 lean=float2(dot(u[13].xyz,b),dot(u[14].xyz,b));
        p.z+=pixel*(0.5*u[0].z+0.25)*min(8.f,pixel*length(lean)/max(abs(dot(u[15].xyz,b)),1e-12f));
        v.cap=float(k)>=u[19].z;
        float3 n=normalize(float3(dot(u[16].xyz,b),dot(u[17].xyz,b),dot(u[18].xyz,b)));
        v.rgb=u[2+(material!=0 && state==0?8+material:1+state)].rgb*(0.65+0.52*max(0.f,dot(n,u[1].xyz)));
    }else{
        float3 q=project3(b,u);
        v.origin=p.xy;
        float2 delta=q.xy-p.xy;
        v.span=length(delta);
        v.axis=v.span>0.?delta/v.span:float2(1.,0.);
        v.radius=u[0].z*(v.span==0.&&pass!=1?3.+float(state):0.5+0.4*float(state));
        float side=(vid&1u)==0?-1.:1.;
        float end=(vid&2u)==0?-1.:1.;
        p=end<0.?p:q;
        p.xy+=v.radius*(v.axis*end+float2(-v.axis.y,v.axis.x)*side);
        p.z=clamp(p.z-0.1*u[1].w,-1.f,1.f);
        v.rgb=u[2+(pass==1?7:pass==3?8:4+state)].rgb;
    }
    v.position=float4((2.*p.xy/u[0].xy-1.)*float2(1.,-1.),0.5*p.z+0.5,1.);
    return v;
}
fragment float4 scene3_fragment(Vertex3 v [[stage_in]],constant float4 *u [[buffer(0)]]) {
    float2 p=v.position.xy;
    int pass=int(u[19].x),material=int(u[19].y);
    float dash=u[0].w;
    float f=1.;
    if(pass!=0){
        float d=clamp(dot(p-v.origin,v.axis),0.f,v.span);
        if(distance(p,v.origin+d*v.axis)>v.radius)discard_fragment();
        if(pass==3 && fmod(d/dash,2.f)>=1.)discard_fragment();
    }else if(v.chosen==2 && fract((p.x+p.y)/dash)<0.18)f=0.77;
    bool preview=pass==0 && material!=0;
    float2 d=abs(fmod(p/dash,float2(5.))-2.5);
    bool mark=preview && ((d.x<0.82 && d.y<0.16)||(material==1 && d.y<0.82 && d.x<0.16));
    bool removal=pass==0 && material==2 && fract((p.x+p.y)/dash)<0.21;
    float3 fill=v.rgb*f;
    if(v.cap==1){
        float pitch=1.25*dash;
        float phase=fract((p.x-p.y)*0.70710678/pitch+0.5);
        float coverage=clamp(0.5+0.04*pitch-abs(phase-0.5)*pitch,0.f,1.f);
        float3 dark=min(u[2].rgb,u[6].rgb);
        if(!preview && v.chosen==0)fill=mix(max(u[2].rgb,u[6].rgb),dark,0.09);
        fill=mix(fill,dark,0.72*coverage);
    }
    float opacity=preview&&!mark?0.55:1.;
    return float4(saturate(mark||removal?u[6].rgb:fill)*opacity,opacity);
}
