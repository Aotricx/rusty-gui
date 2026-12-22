// Synchronous v1 command playback. No WASM memory views survive a Rust call.
// `face` is the weight from the draw stream and rg_measure, plus 1024 for monospaced
// and 2048 for italic text. Measuring and drawing both build their font here.
export function font(size,face) {
    const family=face&1024
        ? 'ui-monospace, SFMono-Regular, Menlo, Consolas, "Liberation Mono", monospace'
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

export function renderer(ctx,decode) {
    const colors = new Map(), images = new Map();
    let bytes = 0, palette, lightPaper, large;
    function css(argb) {
        let result = colors.get(argb);
        if (!result) {
            if(palette) {
                const base=light(argb)===lightPaper?palette.paper:palette.ink;
                const opacity=argb>>>24;
                result=opacity===255?base:'color-mix(in srgb, '+base+' '+opacity*100/255+'%, transparent)';
            } else result = '#' + ((argb << 8 | argb >>> 24) >>> 0).toString(16).padStart(8,'0');
            if (colors.size >= 1024) colors.clear();
            colors.set(argb,result);
        }
        return result;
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
        canvas = document.createElement('canvas');
        canvas.width=w; canvas.height=h;
        canvas.getContext('2d').putImageData(new ImageData(rgba,w,h),0,0);
        const budget = 16 * 1024 * 1024;
        if (!key) return canvas;
        // One image over the budget, such as a 4K desktop frame, stays beside the cache.
        if (rgba.byteLength > budget) { large={key,canvas}; return canvas; }
        while (bytes+rgba.byteLength > budget || images.size>=256) {
            const id=images.keys().next().value;
            const evicted=images.get(id);
            bytes-=4*evicted.width*evicted.height;
            images.delete(id);
        }
        images.set(key,canvas);
        bytes+=rgba.byteLength;
        return canvas;
    }
    return function paint(buffer,ptr,len,scale,api,systemPalette) {
        const view=new DataView(buffer,ptr,len);
        // A root widget may paint over the recorded background after an
        // in-app theme toggle. Follow its first opaque full-surface fill.
        if (systemPalette) {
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
        ctx.fillStyle=css(view.getUint32(0,true));
        ctx.fillRect(0,0,ctx.canvas.width,ctx.canvas.height);
        ctx.setTransform(scale,0,0,scale,0,0);
        ctx.lineCap='round';
        ctx.textBaseline='middle';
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
                    ctx.shadowColor=css(u(14));ctx.shadowBlur=scale*f(18);
                    ctx.shadowOffsetX=scale*f(16);ctx.shadowOffsetY=scale*f(17);
                    path(-f(19));ctx.fillStyle=css(0xff000000);ctx.fill();ctx.restore();
                    break;
                }
                case 3:
                    ctx.font=font(f(16),f(17));ctx.fillStyle=css(u(14));
                    ctx.fillText(decode(new Uint8Array(buffer,ptr+i+96,u(22))),f(6),f(7)+f(9)/2);
                    break;
                case 4:
                    ctx.beginPath();ctx.moveTo(f(6),f(7));ctx.lineTo(f(8),f(9));
                    ctx.strokeStyle=css(u(14));ctx.lineWidth=f(16);ctx.stroke();
                    break;
                case 5:
                    ctx.beginPath();ctx.arc(f(6),f(7),f(8),0,2*Math.PI);
                    ctx.fillStyle=css(u(14));ctx.fill();
                    break;
                case 6: {
                    const id=f(21);
                    const bitmap=image(id,u(22),u(23),()=>{
                        const size=u(22)*u(23)*4;
                        const start=id?api.rg_texture(id):ptr+i+96;
                        if (!start || (id?api.rg_texture_size(id):u(1)-96)!==size)throw Error('Invalid texture');
                        return new Uint8ClampedArray(buffer,start,size);
                    });
                    ctx.save();path();ctx.clip();ctx.globalAlpha=f(20);
                    ctx.drawImage(bitmap,f(16),f(17),f(18),f(19));ctx.restore();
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
        } finally { ctx.restore(); }
    };
}
