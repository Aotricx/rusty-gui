// Top-down coordinates in all passes except the scene's own texture.
uniform sampler2D picture, artwork, sheet;
uniform bool overlay;
uniform vec2 extent, delta;
uniform float tint;
uniform int passKind;
uniform vec4 pane, corners;
out vec4 color;

vec3 sharp(vec2 q) {
    vec3 c=texture(picture,vec2(q.x,1.-q.y)).rgb;
    if(overlay) {
        vec4 a=texture(artwork,q);
        c=mix(c,a.rgb,a.a);
    }
    return c;
}
void main() {
    vec2 p=gl_FragCoord.xy/extent;
    if(passKind<2) {
        vec3 sum=vec3(0.);
        for(int i=-5;i<=5;i++) {
            vec2 q=p+float(i)*delta;
            vec3 c=passKind==0?sharp(q):texture(sheet,q).rgb;
            sum+=float(6-abs(i))*c;
        }
        float grain=fract(dot(floor(gl_FragCoord.xy),vec2(.754877,.56984)));
        color=vec4(sum/36.+(tint+sign(tint)*grain*3.)/255.,1.);
        return;
    }
    vec3 result=sharp(p);
    if(passKind==3) {
        vec2 d=gl_FragCoord.xy-pane.xy;
        vec2 pair=d.y<0.?corners.xy:corners.zw;
        float r=min(d.x<0.?pair.x:pair.y,min(pane.z,pane.w));
        vec2 v=abs(d)-pane.zw+r;
        float distanceToEdge=length(max(v,0.))+min(0.,max(v.x,v.y))-r;
        result=mix(result,texture(sheet,p).rgb,clamp(.5-distanceToEdge,0.,1.));
    }
    color=vec4(result,1.);
}
