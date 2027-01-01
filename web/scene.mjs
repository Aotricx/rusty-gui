// Synchronous v1 command playback. No WASM memory views survive a Rust call.
// `face` is the weight from the draw stream and rg_measure, plus 1024 for monospaced
// and 2048 for italic text. Documents add 4096 for a book face and 8192 for a plain one, both as
// wide as those their makers had. Measuring and drawing both build their font here.
export function font(size,face) {
    const family=face&1024
        ? 'ui-monospace, SFMono-Regular, Menlo, Consolas, "Liberation Mono", monospace'
        : face&4096 ? '"Times New Roman", "Liberation Serif", Times, serif'
        : face&8192 ? 'Helvetica, Arial, "Liberation Sans", sans-serif'
        : 'system-ui, sans-serif';
    return (face&2048?'italic ':'') + (face&1023) + ' ' + size + 'px ' + family;
}

// The browser cannot restyle pixels already drawn on a canvas. In forced
// colors, keep images intact and resolve paint to the user's two system inks.
// This split is where black and white offer equal WCAG contrast.
function light(argb) {
    const channel=shift=>{
        const s=((argb>>>shift)&255)/255;
        return s<=0.04045?s/12.92:((s+0.055)/1.055)**2.4;
    };
    const y=0.2126*channel(16)+0.7152*channel(8)+0.0722*channel(0);
    return y+0.05>=Math.sqrt(1.05*0.05);
}

// What is new in the last frame, or null for all of it.
export function news(api) {
    const count=api.rg_areas_size?.()??-1;
    if(count<0)return null;
    const all=new Float32Array(api.memory.buffer,api.rg_areas(),count*4);
    return Array.from({length:count},(_,i)=>[...all.subarray(i*4,i*4+4)]);
}

export function renderer(ctx,decode,paintings) {
    const colors = new Map(), images = new Map();
    let bytes = 0, palette, lightPaper, large;
    const rgba=argb=>'#' + ((argb << 8 | argb >>> 24) >>> 0).toString(16).padStart(8,'0');
    function css(argb) {
        let result = colors.get(argb);
        if (!result) {
            if(palette) {
                const base=light(argb)===lightPaper?palette.paper:palette.ink;
                const opacity=argb>>>24;
                result=opacity===255?base:'color-mix(in srgb, '+base+' '+opacity*100/255+'%, transparent)';
            } else result = rgba(argb);
            if (colors.size >= 1024) colors.clear();
            colors.set(argb,result);
        }
        return result;
    }
    // To make a canvas costs a phone more than to fill one, so those that nobody needs any more are
    // used again.
    const spare=[];
    function sheet(rgba,w,h) {
        const at=spare.findIndex(c=>c.width===w&&c.height===h);
        const canvas=at<0?document.createElement('canvas'):spare.splice(at,1)[0];
        if(at<0){canvas.width=w;canvas.height=h;}
        canvas.getContext('2d',{willReadFrequently:true}).putImageData(new ImageData(rgba,w,h),0,0);
        return canvas;
    }
    function free(canvas) {
        if(canvas.width*canvas.height>1<<20)return;
        spare.push(canvas);
        if(spare.length>8)spare.shift();
    }
    function image(key,w,h,read) {
        if (key && large?.key===key) return large.canvas;
        let canvas = images.get(key);
        if (canvas) {
            images.delete(key);
            images.set(key,canvas);
            return canvas;
        }
        const rgba=read();
        canvas = sheet(rgba,w,h);
        const budget = 16 * 1024 * 1024;
        if (!key) return canvas;
        // One image over the budget, such as a 4K desktop frame, stays beside the cache.
        if (rgba.byteLength > budget) { large={key,canvas}; return canvas; }
        while (bytes+rgba.byteLength > budget || images.size>=256) {
            const id=images.keys().next().value;
            const evicted=images.get(id);
            bytes-=4*evicted.width*evicted.height;
            images.delete(id);
            free(evicted);
        }
        images.set(key,canvas);
        bytes+=rgba.byteLength;
        return canvas;
    }
    // A shadow is blurred once, as a small one. Its corners are then copied and its sides drawn out
    // between them. To blur a large one again for each frame costs a page without a graphics chip more
    // than everything else in it. Returns false for one too small to be put together like this.
    const shades=new Map(), blots=new Map();
    function shade(scale,f,color) {
        const [dx,dy,blur,spread]=[16,17,18,19].map(n=>f(n)*scale);
        const left=Math.round(f(6)*scale+dx-spread), right=Math.round((f(6)+f(8))*scale+dx+spread);
        const top=Math.round(f(7)*scale+dy-spread), bottom=Math.round((f(7)+f(9))*scale+dy+spread);
        const radii=[10,11,12,13].map(n=>Math.min((right-left)/2,(bottom-top)/2,Math.max(0,f(n)*scale+spread)));
        // A blur of n has the standard deviation n/2. Nothing is seen of it beyond three of those.
        const reach=Math.ceil(blur*1.5)+2, side=2*reach+Math.ceil(Math.max(...radii)), size=2*side+2;
        if(!(blur>0)) return false;
        // A round or small one has no sides to draw out. It is kept whole.
        const whole=right-left<2*(side-reach)+2 || bottom-top<2*(side-reach)+2;
        if(whole) return blot(right-left,bottom-top,left,top,blur,radii,reach,color);
        if(size>2048) return false;
        const key=[color,blur,...radii].join();
        let small=shades.get(key);
        shades.delete(key);
        if(!small) {
            small=document.createElement('canvas');
            small.width=small.height=size;
            const pen=small.getContext('2d');
            if(!pen?.roundRect) return false;
            pen.shadowColor=css(color);pen.shadowBlur=blur;
            // The shape itself stays outside of the picture.
            pen.shadowOffsetX=2*size;
            pen.beginPath();
            pen.roundRect(reach-2*size,reach,size-2*reach,size-2*reach,radii);
            pen.fill();
            if(shades.size>=16)shades.delete(shades.keys().next().value);
        }
        shades.set(key,small);
        const cut=(from,to)=>[[from-reach,side,0],[from-reach+side,to-from+2*(reach-side),side],[to+reach-side,side,side+2]];
        // The middle lies under what throws the shadow, unless that is far away from it.
        const hidden=spread+Math.max(Math.abs(dx),Math.abs(dy))<=reach;
        ctx.setTransform(1,0,0,1,0,0);
        ctx.imageSmoothingEnabled=false;
        cut(left,right).forEach(([x,w,sx],i)=>cut(top,bottom).forEach(([y,h,sy],k)=>{
            if(i===1&&k===1&&hidden||!w||!h)return;
            ctx.drawImage(small,sx,sy,i===1?2:side,k===1?2:side,x,y,w,h);
        }));
        return true;
    }
    function blot(w,h,left,top,blur,radii,reach,color) {
        const [across,down]=[w+2*reach,h+2*reach];
        // What is larger or of a new size in every frame costs more to keep than to draw.
        if(w<=0 || h<=0 || across*down>512*512) return false;
        const key=[w,h,color,blur,...radii].join();
        let one=blots.get(key);
        blots.delete(key);
        if(!one) {
            one=document.createElement('canvas');
            one.width=across;one.height=down;
            // A moving chart tooltip changes width with the value. Keep its small
            // shadow CPU-side to spare WebKit a readback on each new size.
            const pen=one.getContext('2d',{willReadFrequently:true});
            if(!pen?.roundRect) return false;
            pen.shadowColor=css(color);pen.shadowBlur=blur;pen.shadowOffsetX=2*across;
            pen.beginPath();pen.roundRect(reach-2*across,reach,w,h,radii);pen.fill();
            if(blots.size>=64)blots.delete(blots.keys().next().value);
        }
        blots.set(key,one);
        ctx.setTransform(1,0,0,1,0,0);
        ctx.drawImage(one,left-reach,top-reach);
        return true;
    }
    // With `keep` it paints over what is there, without the background of the stream.
    // With `areas`, a list of [x,y,width,height], it paints only there and leaves the rest as it is.
    return function paint(buffer,ptr,len,scale,api,systemPalette,keep=false,areas=null) {
        const view=new DataView(buffer,ptr,len);
        // A root widget may paint over the recorded background after an
        // in-app theme toggle. Follow its first opaque full-surface fill.
        if (systemPalette && !keep) {
            const firstQuad=len>=100 && view.getUint32(4,true)===1
                && view.getFloat32(28,true)<=0 && view.getFloat32(32,true)<=0
                && view.getFloat32(36,true)*scale>=ctx.canvas.width-1
                && view.getFloat32(40,true)*scale>=ctx.canvas.height-1
                && (view.getUint32(60,true)>>>24)===255;
            const mode=light(view.getUint32(firstQuad?60:0,true));
            if(mode!==lightPaper)colors.clear();
            lightPaper=mode;
        }
        if(palette!==systemPalette)colors.clear();
        palette=systemPalette;
        ctx.setTransform(1,0,0,1,0,0);
        if (areas) {
            ctx.save();
            ctx.beginPath();
            for(const [x,y,w,h] of areas) {
                // Whole pixels, so that no edge of an area is seen.
                const left=Math.floor(x*scale), top=Math.floor(y*scale);
                ctx.rect(left,top,Math.ceil((x+w)*scale)-left,Math.ceil((y+h)*scale)-top);
            }
            ctx.clip();
        }
        if (!keep) {
            ctx.fillStyle=css(view.getUint32(0,true));
            ctx.fillRect(0,0,ctx.canvas.width,ctx.canvas.height);
        }
        ctx.setTransform(scale,0,0,scale,0,0);
        ctx.lineCap='round';
        ctx.textBaseline='middle';
        // The page may run from the right. Every text says for itself where it begins.
        ctx.textAlign='left';
        ctx.direction='ltr';
        let i=4;
        const u=n=>view.getUint32(i+n*4,true);
        const f=n=>view.getFloat32(i+n*4,true);
        const path=(inset=0)=>{
            const x=f(6)+inset, y=f(7)+inset, w=f(8)-2*inset, h=f(9)-2*inset;
            ctx.beginPath();
            if (w<=0 || h<=0) return;
            const r=n=>Math.min(w/2,h/2,Math.max(0,f(n)-inset));
            if (!(u(10)|u(11)|u(12)|u(13))) ctx.rect(x,y,w,h);
            else if(ctx.roundRect) ctx.roundRect(x,y,w,h,[r(10),r(11),r(12),r(13)]);
            else {
                ctx.moveTo(x+r(10),y);
                ctx.arcTo(x+w,y,x+w,y+h,r(11)); ctx.arcTo(x+w,y+h,x,y+h,r(12));
                ctx.arcTo(x,y+h,x,y,r(13)); ctx.arcTo(x,y,x+w,y,r(10)); ctx.closePath();
            }
        };
        let prev=-1;
        ctx.save();
        try {
            for (;i<len;i+=u(1)) {
                if (u(1)<96 || i+u(1)>len) throw Error('Invalid scene length');
                if(prev<0 || [2,3,4,5].some(n=>u(n)!==view.getUint32(prev+n*4,true))) {
                    ctx.restore();ctx.save();
                    ctx.beginPath();ctx.rect(f(2),f(3),f(4),f(5));ctx.clip();
                    prev=i;
                }
                switch (u(0)) {
                case 1:
                    if (u(14)>>>24) { path();ctx.fillStyle=css(u(14));ctx.fill(); }
                    if (f(16)>0 && u(15)>>>24) {
                        path(f(16)/2);ctx.lineWidth=f(16);ctx.strokeStyle=palette?.ink??css(u(15));ctx.stroke();
                    }
                    break;
                case 2: {
                    if(palette)break;
                    ctx.save();
                    path();ctx.rect(f(2),f(3),f(4),f(5));ctx.clip('evenodd');
                    if(!shade(scale,f,u(14))){
                        ctx.shadowColor=css(u(14));ctx.shadowBlur=scale*f(18);
                        // What throws it stays out of the picture, or a spread one shows its black edge.
                        const far=ctx.canvas.width/scale+f(6)+f(8)+100;
                        ctx.shadowOffsetX=scale*(f(16)+far);ctx.shadowOffsetY=scale*f(17);
                        ctx.translate(-far,0);path(-f(19));ctx.fillStyle=css(0xff000000);ctx.fill();
                    }
                    ctx.restore();
                    break;
                }
                case 3:
                    ctx.font=font(f(16),f(17));ctx.fillStyle=css(u(14));
                    if(u(23))ctx.direction='rtl';
                    ctx.fillText(decode(new Uint8Array(buffer,ptr+i+96,u(22))),f(6),f(7)+f(9)/2);
                    if(u(23))ctx.direction='ltr';
                    break;
                case 4:
                    ctx.beginPath();ctx.moveTo(f(6),f(7));ctx.lineTo(f(8),f(9));
                    ctx.strokeStyle=css(u(14));ctx.lineWidth=f(16);ctx.stroke();
                    break;
                case 5:
                    ctx.beginPath();ctx.arc(f(6),f(7),f(8),0,2*Math.PI);
                    ctx.fillStyle=css(u(14));ctx.fill();
                    break;
                case 12: {
                    // All bands of a shaded chart share the same outline.
                    const n=u(22),start=24+2*n,end=u(1)/4;
                    const stroke=f(16);
                    if(n<(stroke>0?2:3) || start>=end || (end-start)%3)throw Error('Invalid chart bands');
                    const shape=new Path2D();
                    const x=v=>f(10)*v+f(14), y=v=>f(13)*v+f(15);
                    shape.moveTo(x(f(24)),y(f(25)));
                    for(let k=1;k<n;k++)shape.lineTo(x(f(24+2*k)),y(f(25+2*k)));
                    if(stroke>0){
                        // A pair of stops keeps each column a single color.
                        const from=f(start),to=f(end-2),span=to-from;
                        if(!(span>0))break;
                        const ink=ctx.createLinearGradient(x(from),0,x(to),0);
                        for(let k=start;k<end;k+=3){
                            const color=css(u(k+2));
                            ink.addColorStop((f(k)-from)/span,color);
                            ink.addColorStop((f(k+1)-from)/span,color);
                        }
                        ctx.save();
                        ctx.beginPath();ctx.rect(f(6),f(7),f(8),f(9));ctx.clip();
                        ctx.globalAlpha=f(20);ctx.lineJoin='round';
                        ctx.lineWidth=stroke*Math.abs(f(10));ctx.strokeStyle=ink;
                        ctx.stroke(shape);ctx.restore();
                        break;
                    }
                    shape.closePath();
                    for(let k=start;k<end;k+=3){
                        ctx.save();
                        ctx.beginPath();ctx.rect(f(6),y(f(k)),f(8),f(13)*(f(k+1)-f(k)));ctx.clip();
                        ctx.globalAlpha=f(20);ctx.fillStyle=css(u(k+2));ctx.fill(shape);
                        ctx.restore();
                    }
                    break;
                }
                case 9:
                case 11: {
                    // One compact group of paths or particles, in the original paint order.
                    const end=u(1)/4;
                    ctx.save();
                    try {
                        if(u(0)===9){
                            ctx.beginPath();ctx.rect(f(6),f(7),f(8),f(9));ctx.clip();
                        }
                        ctx.transform(f(10),f(11),f(12),f(13),f(14),f(15));
                        ctx.globalAlpha=f(20);
                        if(u(0)===11){
                            if((end-24)%4)throw Error('Invalid dots');
                            for(let n=24;n<end;n+=4){
                                ctx.beginPath();ctx.arc(f(n),f(n+1),f(n+2),0,2*Math.PI);
                                ctx.fillStyle=css(u(n+3));ctx.fill();
                            }
                            break;
                        }
                        ctx.lineJoin='round';
                        for(let n=24;n<end;){
                            if(n+9>end)throw Error('Invalid path header');
                            // The illustration keeps its own colors just like the raster image.
                            const ink=palette?rgba(u(n)):css(u(n)),width=f(n+1),count=u(n+8);
                            ctx.save();
                            try {
                                ctx.transform(f(n+2),f(n+3),f(n+4),f(n+5),f(n+6),f(n+7));
                                n+=9;
                                ctx.beginPath();
                                for(let k=0;k<count;k++){
                                    if(n>=end)throw Error('Missing path verb');
                                    const verb=u(n++),size=verb===4?0:verb<2?2:verb*2;
                                    if(n+size>end)throw Error('Invalid path points');
                                    switch(verb){
                                    case 0: ctx.moveTo(f(n),f(n+1));break;
                                    case 1: ctx.lineTo(f(n),f(n+1));break;
                                    case 2: ctx.quadraticCurveTo(f(n),f(n+1),f(n+2),f(n+3));break;
                                    case 3: ctx.bezierCurveTo(f(n),f(n+1),f(n+2),f(n+3),f(n+4),f(n+5));break;
                                    case 4: ctx.closePath();break;
                                    default: throw Error('Invalid path verb');
                                    }
                                    n+=size;
                                }
                                if(width){ctx.lineWidth=width;ctx.strokeStyle=ink;ctx.stroke();}
                                else {ctx.fillStyle=ink;ctx.fill();}
                            } finally {ctx.restore();}
                        }
                    } finally {ctx.restore();}
                    break;
                }
                case 10:
                case 6: {
                    const id=f(21), start=id?api.rg_texture(id):ptr+i+96;
                    // One picture that is gone is left out, instead of ending the whole page.
                    if(id&&!images.has(id)&&!start)break;
                    const bitmap=image(id,u(22),u(23),()=>{
                        const size=u(22)*u(23)*4;
                        if (!start || (id?api.rg_texture_size(id):u(1)-96)!==size)throw Error('Invalid texture');
                        return new Uint8ClampedArray(buffer,start,size);
                    });
                    // A plain, whole texture already stops at its own edges.
                    if(u(0)===6 && (u(22)===1 || u(23)===1) && f(20)===1 && !(u(10)|u(11)|u(12)|u(13))
                        && f(6)===f(16) && f(7)===f(17) && f(8)===f(18) && f(9)===f(19)){
                        ctx.drawImage(bitmap,f(16),f(17),f(18),f(19));
                        if(!id)free(bitmap);
                        break;
                    }
                    ctx.save();
                    if(u(0)===10)ctx.transform(f(10),f(11),f(12),f(13),f(14),f(15));
                    else {path();ctx.clip();}
                    ctx.globalAlpha=f(20);
                    ctx.drawImage(bitmap,f(16),f(17),f(18),f(19));ctx.restore();
                    // One without a number is different every time.
                    if(!id)free(bitmap);
                    break;
                }
                case 8: {
                    const scene=paintings?.scene?.(u(22));
                    if(scene){
                        ctx.save();path();ctx.clip();
                        const ratio=100*scale;
                        if(f(20)===1 && ctx.canvas.parentElement){
                            // Open the UI at precisely this paint slot. Later commands, such as
                            // the field and its popup, paint over the opening as usual.
                            const x=v=>v*ratio/ctx.canvas.width+'%', y=v=>v*ratio/ctx.canvas.height+'%';
                            Object.assign(scene.style,{position:'absolute',pointerEvents:'none',zIndex:'-1',
                                left:x(f(16)),top:y(f(17)),width:x(f(18)),height:y(f(19))});
                            if(!scene.parentElement)ctx.canvas.after(scene);
                            ctx.clearRect(f(16),f(17),f(18),f(19));
                        }else{
                            ctx.globalAlpha=f(20);ctx.drawImage(scene,f(16),f(17),f(18),f(19));
                        }
                        ctx.restore();break;
                    }
                    const film=paintings?.film?.(u(22));
                    if(film){
                        ctx.save();path();ctx.clip();ctx.globalAlpha=f(20);
                        ctx.drawImage(film,f(16),f(17),f(18),f(19));ctx.restore();
                        break;
                    }
                    // Pixel on pixel, or it would no longer be what was looked at.
                    const picture=paintings?.get(u(22));
                    if(!picture)break;
                    ctx.save();ctx.setTransform(1,0,0,1,0,0);ctx.globalAlpha=f(20);
                    ctx.drawImage(picture,Math.round(f(16)*scale),Math.round(f(17)*scale));ctx.restore();
                    break;
                }
                case 7: {
                    const n=u(22);
                    if (n<3 || u(1)<96+8*n) throw Error('Invalid area');
                    ctx.beginPath();ctx.moveTo(f(24),f(25));
                    for(let k=1;k<n;k++)ctx.lineTo(f(24+2*k),f(25+2*k));
                    ctx.closePath();ctx.fillStyle=css(u(14));ctx.fill();
                    break;
                }
                default: throw Error('Unsupported draw command');
                }
            }
        } finally { ctx.restore();if(areas)ctx.restore(); }
    };
}

// Pictures a module paints in parts, looks at and then shows as they are. Each has a canvas with a
// pixel for each one of the screen.
export function paintings(decode) {
    const all=new Map();
    let chain, known;
    const pen=(w,h)=>{
        const canvas=document.createElement('canvas');
        canvas.width=w;canvas.height=h;
        return canvas.getContext('2d',{alpha:false});
    };
    const free=context=>{context.canvas.width=context.canvas.height=0;};
    // Grows and never shrinks, so that paintings of different sizes do not take turns with it.
    const grow=(context,w,h)=>{
        const {canvas}=context;
        if(canvas.width<w)canvas.width=w;
        if(canvas.height<h)canvas.height=h;
        return context;
    };
    // Lines of one pixel beside a grey. Their light is known, so they tell whether the browser mixes
    // and gives back what is there. Some browsers give wrong pixels to protect a person.
    function lines(w,h) {
        if(known?.canvas.width===w&&known.canvas.height===h)return known.canvas;
        const line=pen(2,1);
        known??=pen(w,h);
        known.canvas.width=w;known.canvas.height=h;
        line.fillStyle='#000';line.fillRect(0,0,1,1);
        line.fillStyle='#fff';line.fillRect(1,0,1,1);
        known.fillStyle=known.createPattern(line.canvas,'repeat');known.fillRect(0,0,w,h);
        known.fillStyle='#808080';known.fillRect(w>>1,0,w,h);
        return known.canvas;
    }
    const LINES=127, GREY=56, NEAR=12;
    return {
        get:id=>all.get(id)?.context.canvas,
        paint(id,w,h,scale,start,buffer,ptr,len,api,palette) {
            let one=all.get(id);
            if(!one) {
                const context=pen(w,h);
                if(!context)return;
                all.set(id,one={context,paint:renderer(context,decode)});
            }
            one.paint(buffer,ptr,len,scale,api,palette,!start);
            // A browser puts off what it is told to paint. Asking for a pixel makes it finish, so the
            // module learns what this part cost and can leave the rest for another frame.
            one.context.getImageData(0,0,1,1);
        },
        // The mean light of parts `part` pixels wide. The numbers of colors are made light by multiplying
        // the picture with itself: v*v*(3/4+v/4). Then it is halved, and each half is an exact mean.
        light(id,part,wide,high,out) {
            const from=all.get(id)?.context.canvas;
            if(!from)return false;
            chain??=[pen(1,1)];
            if(!chain[0])return false;
            const halves=Math.floor(Math.log2(part)), step=2**halves;
            const even=v=>Math.ceil(v/step)*step;
            const below=even(from.height+2*part), extra=even(4*part), columns=Math.max(wide,8);
            let w=even(columns*part), h=below+extra;
            const test=lines(w,extra);
            const mix=grow(chain[0],w,h);
            mix.globalAlpha=1;mix.globalCompositeOperation='source-over';
            mix.fillStyle='#000';mix.fillRect(0,0,w,h);
            for(const [how,much] of [['source-over',1],['multiply',1],['multiply',0.25]]) {
                mix.globalCompositeOperation=how;mix.globalAlpha=much;
                mix.drawImage(from,0,0);mix.drawImage(test,0,below);
            }
            let last=mix.canvas;
            const smaller=(i,tw,th,cw,ch)=>{
                const next=grow(chain[i]??=pen(1,1),cw,ch);
                next.globalCompositeOperation='source-over';
                next.fillStyle='#000';next.fillRect(0,0,cw,ch);
                next.imageSmoothingEnabled=true;next.imageSmoothingQuality='low';
                next.drawImage(last,0,0,w,h,0,0,tw,th);
                last=next.canvas;w=tw;h=th;
                return next;
            };
            for(let i=1;i<=halves;i++)smaller(i,w/2,h/2,w/2,h/2);
            const rest=part/step, rows=Math.ceil(h/rest);
            // The last one gets a place of its own, since only this one is read.
            const end=smaller(16,w/rest,h/rest,Math.ceil(w/rest),rows);
            const row=Math.floor((below+extra/2)/part);
            const seen=end.getImageData(0,0,columns,row+1).data;
            for(const [at,light] of [[0.15,LINES],[0.35,LINES],[0.65,GREY],[0.85,GREY]]) {
                const i=(row*columns+Math.floor(columns*at))*4;
                for(let c=0;c<3;c++)if(Math.abs(seen[i+c]-light)>NEAR)return false;
            }
            for(let y=0;y<high;y++)out.set(seen.subarray(y*columns*4,(y*columns+wide)*4),y*wide*4);
            return true;
        },
        drop(id) {
            const one=all.get(id);
            if(one)free(one.context);
            all.delete(id);
        },
        clear() {
            for(const id of [...all.keys()])this.drop(id);
            for(const context of [...chain??[],known])if(context)free(context);
            chain=known=undefined;
        }
    };
}
