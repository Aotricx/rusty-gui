// Retained WebGL 2 attachments for the portable image command.
// Each call borrows Wasm memory only until it returns. The compositor uses
// a transparent opening in paint order, including for fractional clips and overlays.
const vertex = `#version 300 es
layout(location=0) in vec3 a;
layout(location=1) in vec3 b;
layout(location=2) in float state;
uniform vec4 rows[3];
uniform vec3 normals[3], light, ink[11];
uniform vec2 size;
uniform float width, pixel;
uniform int pass, material;
out vec3 rgb;
flat out vec2 origin, axis;
flat out float span, radius;
flat out int chosen, cap;
uniform vec2 section;
vec3 project(vec3 p) {
    if(pass==1) return vec3(p.xy,0.);
    vec4 q=vec4(p,1.);
    return vec3(dot(rows[0],q),dot(rows[1],q),dot(rows[2],q));
}
void main(){
    vec3 p=project(a);
    cap=pass==0 && float(gl_VertexID)>=section.x?1:0;
    chosen=cap==1?int(section.y):int(state);
    if(pass==0){
        // A surface gives way by as much as it drops under half a line, or the line would sink into it.
        vec2 lean=vec2(dot(rows[0].xyz,b),dot(rows[1].xyz,b));
        p.z+=pixel*(0.5*width+0.25)*min(8.,pixel*length(lean)/max(abs(dot(rows[2].xyz,b)),1e-12));
        vec3 n=normalize(vec3(dot(normals[0],b),dot(normals[1],b),dot(normals[2],b)));
        rgb=ink[material!=0 && chosen==0?8+material:1+chosen]*(0.65+0.52*max(0.,dot(n,light)));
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
        rgb=ink[pass==1?7:pass==3?8:4+chosen];
    }
    gl_Position=vec4((2.*p.xy/size-1.)*vec2(1.,-1.),p.z,1.);
}`;
const fragment = `#version 300 es
precision highp float;
precision highp int;
in vec3 rgb;
flat in vec2 origin, axis;
flat in float span, radius;
flat in int chosen, cap;
uniform vec3 ink[11];
uniform vec2 size;
uniform int pass, material;
uniform float dash;
out vec4 color;
void main(){
    vec2 p=vec2(gl_FragCoord.x,size.y-gl_FragCoord.y);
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
        vec3 dark=min(ink[0],ink[4]);
        if(!preview && chosen==0)fill=mix(max(ink[0],ink[4]),dark,0.09);
        fill=mix(fill,dark,0.72*coverage);
    }
    color=vec4(mark||removal?ink[4]:fill,preview&&!mark?0.55:1.);
}`;

function device(gl){
    const program=gl.createProgram();
    for(const [type,source] of [[gl.VERTEX_SHADER,vertex],[gl.FRAGMENT_SHADER,fragment]]){
        const shader=gl.createShader(type);
        gl.shaderSource(shader,source);
        gl.compileShader(shader);
        gl.attachShader(program,shader);
        gl.deleteShader(shader);
    }
    gl.linkProgram(program);
    if(!gl.getProgramParameter(program,gl.LINK_STATUS))throw Error(gl.getProgramInfoLog(program));
    gl.useProgram(program);
    const at=name=>gl.getUniformLocation(program,name);
    const u=Object.fromEntries(['material','rows','normals','light','ink','size','width','pixel','pass','dash','section'].map(n=>[n,at(n)]));
    const meshes=new Map(), queue=[];
    // getError can wait for the GPU. Check new storage together at frame end.
    let verify=true, grid;
    const buffer=()=>{const b=gl.createBuffer();if(!b)throw Error('3D allocation');return b;};
    function allocate(count,firstId=0){
        verify=true;
        const geometry=buffer(),mask=buffer();
        gl.bindBuffer(gl.ARRAY_BUFFER,geometry);
        gl.bufferData(gl.ARRAY_BUFFER,count*28,gl.STATIC_DRAW);
        return {geometry,mask,count,firstId,head:new Map(),next:new Int32Array(count),
            flags:new Uint8Array(count),active:[],fresh:true,at:0};
    }
    function append(part,data){
        if(!data.length)return;
        const {geometry,head,next}=part;
        gl.bindBuffer(gl.ARRAY_BUFFER,geometry);
        gl.bufferSubData(gl.ARRAY_BUFFER,part.at*28,data);
        const ids=new Uint32Array(data.buffer,data.byteOffset,data.length);
        for(let j=6;j<ids.length;j+=7){
            const i=part.at++;
            if(i<part.firstId)continue; // Section contours never share a selection mask with an edge.
            const id=ids[j];
            next[i]=head.get(id)??-1;head.set(id,i);
        }
    }
    function release(part){
        gl.deleteBuffer(part.geometry);gl.deleteBuffer(part.mask);
    }
    let pending;
    function draw(part,pass,args){
        if(!part.count)return;
        const {geometry,mask,count,head,next,flags,active}=part;
        gl.uniform1i(u.pass,pass);
        gl.bindBuffer(gl.ARRAY_BUFFER,geometry);
        for(let j=0;j<2;j++){
            gl.enableVertexAttribArray(j);
            gl.vertexAttribPointer(j,3,gl.FLOAT,false,28,j*12);

        }
        gl.bindBuffer(gl.ARRAY_BUFFER,mask);
        const update=(id,state)=>{
            for(let i=head.get(id)??-1;i>=0;i=next[i])flags[i]=state;
        };
        let dirty=part.fresh||active.length;
        for(const id of active)update(id,0);
        active.length=0;
        if(args){
            const ids=new Uint32Array(args.buffer,args.byteOffset,args.length);
            for(let j=28;j<args.length;j+=3){
                if((args[j]===2)!==(pass===0))continue;
                const id=ids[j+1];update(id,args[j+2]);active.push(id);dirty=true;
            }
        }
        if(part.fresh){
            verify=true;
            gl.bufferData(gl.ARRAY_BUFFER,flags,gl.DYNAMIC_DRAW);
            part.fresh=false;
        }else if(dirty)gl.bufferSubData(gl.ARRAY_BUFFER,0,flags);
        gl.enableVertexAttribArray(2);
        gl.vertexAttribPointer(2,1,gl.UNSIGNED_BYTE,false,0,0);

        if(pass){
            for(let i=0;i<3;i++)gl.vertexAttribDivisor(i,1);
            gl.drawArraysInstanced(gl.TRIANGLE_STRIP,0,4,count);
            for(let i=0;i<3;i++)gl.vertexAttribDivisor(i,0);
        }
        else gl.drawArrays(gl.TRIANGLES,0,count);
    }
    const fill=at('ink[1]');
    function place(args){
        gl.uniform3fv(fill,args.subarray(25,28));
        gl.uniform1i(u.material,args[24]);
        gl.uniform2f(u.section,args[22],args[23]);
        gl.uniform4fv(u.rows,args.subarray(0,12));
        gl.uniform3fv(u.normals,args.subarray(12,21));
    }
    return (op,key,data)=>{
        if(op===1){
            const [w,h,width,dash,pixel]=data, canvas=gl.canvas;
            if(w!==canvas.width||h!==canvas.height)verify=true;
            if(w!==canvas.width)canvas.width=w;
            if(h!==canvas.height)canvas.height=h;
            if(gl.drawingBufferWidth!==w||gl.drawingBufferHeight!==h)return false;
            gl.viewport(0,0,w,h);
            gl.uniform2f(u.size,w,h);
            gl.uniform1f(u.width,width);gl.uniform1f(u.dash,dash);gl.uniform1f(u.pixel,pixel);
            gl.uniform3fv(u.ink,data.subarray(5,38));
            gl.uniform3fv(u.light,data.subarray(38,41));
            gl.clearColor(data[5],data[6],data[7],1);
            gl.depthMask(true);gl.clear(gl.COLOR_BUFFER_BIT|gl.DEPTH_BUFFER_BIT);
            queue.length=0;
            for(const m of meshes.values())m.used=false;
            if(data.length>41){
                const lines=new Float32Array((data.length-41)/6*7);
                for(let i=41,j=0;i<data.length;i+=6,j+=7)lines.set(data.subarray(i,i+6),j);
                const count=lines.length/7;
                if(!grid||count>grid.flags.length){
                    if(grid)release(grid);
                    grid=allocate(count,count);
                }
                grid.at=0;grid.count=count;
                append(grid,lines);
                gl.disable(gl.DEPTH_TEST);draw(grid,1);
            }
            gl.enable(gl.DEPTH_TEST);gl.depthFunc(gl.LESS);
        }else if(op===2)return meshes.has(key);
        else if(op===7){
            const [triangles,lines,contours]=new Uint32Array(data.buffer,data.byteOffset,data.length);
            pending={faces:allocate(3*triangles),edges:allocate(lines,contours)};
        }else if(op===8)append(pending.faces,data);
        else if(op===9)append(pending.edges,data);
        else if(op===3){
            append(pending.edges,data);
            meshes.set(key,pending);pending=null;
        }else if(op===4){
            const m=meshes.get(key);m.used=true;
            place(data);
            if(data[24]){
                gl.colorMask(false,false,false,false);
                draw(m.faces,0,data);
                gl.colorMask(true,true,true,true);
                gl.depthFunc(gl.EQUAL);gl.enable(gl.BLEND);
                gl.blendFuncSeparate(gl.SRC_ALPHA,gl.ONE_MINUS_SRC_ALPHA,gl.ZERO,gl.ONE);
                draw(m.faces,0,data);
                gl.disable(gl.BLEND);gl.depthFunc(gl.LESS);
            }else draw(m.faces,0,data);
            if(data[21])queue.push([m.edges,data.slice()]);
        }else if(op===5){
            gl.depthMask(false);
            for(const pass of [3,2]){
                gl.depthFunc(pass===3?gl.GREATER:gl.LEQUAL);
                for(const [lines,args] of queue){
                    if(pass===3&&args[21]!==2)continue;
                    place(args);draw(lines,pass,args);
                }
            }
            for(const [k,m] of meshes)if(!m.used){release(m.faces);release(m.edges);meshes.delete(k);}
            if(verify){
                if(gl.getError()!==gl.NO_ERROR)throw Error('3D drawing failed');
                verify=false;
            }
        }
        return true;
    };
}

export function scenes3d(redraw){
    const views=new Map(), pictures=new Map();
    let serial=0;
    function init(){
        const canvas=document.createElement('canvas');
        const gl=canvas.getContext('webgl2',{alpha:false,depth:true,antialias:true,preserveDrawingBuffer:true});
        const v={canvas,gl,changed:false};
        if(gl){
            canvas.addEventListener('webglcontextlost',e=>{
                e.preventDefault();v.draw=null;v.changed=true;redraw();
            });
            canvas.addEventListener('webglcontextrestored',()=>{
                v.changed=true;redraw();
            });
        }
        return v;
    }
    function drop(id){
        const v=views.get(id);
        if(!v)return;
        pictures.delete(v.token);views.delete(id);v.canvas.remove();v.canvas.width=v.canvas.height=0;
    }
    function call(memory,id,op,key,ptr,len){
        let v=views.get(id);
        if(op===6){drop(id);return 0;}
        if(op===0)return +!v?.changed;
        try{
            if(!v){v=init();views.set(id,v);}
            v.changed=false;
            if(!v.gl||v.failed||v.gl.isContextLost())return 0;
            v.draw??=device(v.gl);
            if(!v.draw(op,key,new Float32Array(memory,ptr,len)))return 0;
            if(op!==5)return 1;
            pictures.delete(v.token);
            // A new image number makes even an in-place turn visible to patch tracking.
            v.token=0x80000000+(++serial%0x80000000);
            pictures.set(v.token,v.canvas);
            return v.token;
        }catch(error){
            if(v&&!v.gl?.isContextLost()){v.failed=true;v.draw=null;}
            console.warn('Using software for 3D',error);
            return 0;
        }
    }
    return {call,picture:id=>pictures.get(id),clear:()=>{for(const id of views.keys())drop(id);}};
}
