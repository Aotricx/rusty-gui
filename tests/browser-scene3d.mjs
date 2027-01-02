// Run with the built scene3d_web.wasm path, followed by chromium or webkit.
// Uses the optional browser test driver already used by browser-engines.mjs.
import {createRequire} from 'node:module';
import {readFileSync} from 'node:fs';
import assert from 'node:assert/strict';
const driver=createRequire(import.meta.url)(process.env.PLAYWRIGHT_CORE||'playwright-core');
const [, , modulePath, engine='chromium', route='']=process.argv;
const browser=await driver[engine].launch({headless:true,executablePath:process.env.BROWSER_EXECUTABLE});
try{
    const page=await browser.newPage({viewport:{width:800,height:560},deviceScaleFactor:2,reducedMotion:'reduce'});
    const errors=[];
    page.on('pageerror',e=>errors.push(e.message));
    await page.route('**/*',request=>{
        const name=new URL(request.request().url()).pathname.slice(1);
        if(!name)return request.fulfill({contentType:'text/html',body:'<link rel="stylesheet" href="gallery.css"><div id="gallery"></div>'});
        if(name==='view.wasm')return request.fulfill({contentType:'application/wasm',body:readFileSync(modulePath)});
        if(!/^[a-z0-9]+\.(css|mjs)$/.test(name))return request.abort();
        return request.fulfill({contentType:name.endsWith('css')?'text/css':'text/javascript',body:readFileSync('web/'+name)});
    });
    await page.goto('https://example.test/');
    await page.evaluate(async route=>{
        const {mount}=await import('./host.mjs');
        const module=await WebAssembly.compileStreaming(fetch('view.wasm'));
        const instantiate=WebAssembly.instantiate;
        window.checks=[];
        const prototype=WebGL2RenderingContext.prototype;
        const getError=prototype.getError;
        let frame=null;
        prototype.getError=function(){
            if(frame)frame.checks++;
            return getError.call(this);
        };
        window.uploads=0;
        window.paints=0;
        WebAssembly.instantiate=async(m,imports)=>{
            const render=imports.env.rg_scene3d;
            imports.env.rg_scene3d=(...args)=>{
                if(args[1]===1)frame={checks:0,upload:false};
                if(args[1]===3){uploads++;frame.upload=true;}
                if(args[1]===5)paints++;
                const result=render(...args);
                if(args[1]===5){checks.push(frame);frame=null;}
                return result;
            };
            return instantiate(m,imports);
        };
        window.app=await mount(document.querySelector('#gallery'),module,{route});
        window.gpu=document.querySelectorAll('canvas')[1];
        window.gl=gpu.getContext('webgl2');
        window.field=()=>document.querySelector('[aria-label="Radius"]').getBoundingClientRect().x;
    },route);
    const click=async label=>{
        const b=await page.locator('[aria-label="'+label+'"]').first().boundingBox();
        assert(b,label);
        await page.mouse.click(b.x+b.width/2,b.y+b.height/2);
    };
    const until=async(fn,arg)=>page.waitForFunction(fn,arg,{timeout:5000});
    const count=()=>page.evaluate(()=>paints);
    const before=await page.evaluate(()=>field());
    if(route==='handles'){
        const grip=await page.locator('[aria-label="Move along X"]').first().boundingBox();
        assert(grip);
        const x=grip.x+grip.width/2, y=grip.y+grip.height/2;
        await page.mouse.move(x,y);
        await page.mouse.down();
        await page.mouse.move(x+35,y+12,{steps:3});
        await until(start=>Math.abs(field()-start)>12,before);
        await page.keyboard.press('Escape');
        await page.mouse.up();
        await until(start=>Math.abs(field()-start)<0.01,before);
        await page.keyboard.press('ArrowRight');
        await until(start=>Math.abs(field()-start)>1,before);
        await page.keyboard.press('Enter');
        await page.keyboard.press('ArrowLeft');
        await page.keyboard.press('Enter');
        await until(start=>Math.abs(field()-start)<0.01,before);
    }
    await page.mouse.move(350,310);
    await page.mouse.down();
    await page.mouse.move(420,330,{steps:4});
    await page.mouse.up();
    await until(x=>Math.abs(field()-x)>5,before);
    const checks=await page.evaluate(()=>window.checks);
    assert(checks.some(f=>f.upload && f.checks===1),'new geometry needs a single error check');
    assert(checks.every(f=>f.checks<=1) && checks.some(f=>!f.checks),'GPU check on every turn');
    await click('Ring');
    await until(()=>document.querySelector('.rg-tree').textContent.includes('8 selected'));
    assert.equal(await page.evaluate(()=>uploads),1);
    const idle=await count();
    await click('Objects');
    await until(()=>document.querySelector('[role="listbox"]'));
    await page.keyboard.press('Escape');
    await until(()=>!document.querySelector('[role="listbox"]'));
    assert.equal(await count(),idle,'popup repainted the model');
    // The same portable contact path as the phone host, including both IDs.
    const old=await page.evaluate(()=>field());
    await page.evaluate(()=>{
        const surface=document.querySelector("canvas");
        for(const [id,phase,x,y] of [[1,0,300,310],[2,0,480,320],[1,1,290,310],
            [2,1,510,350],[2,2,510,350],[1,2,290,310]]){
            surface.dispatchEvent(new PointerEvent(['pointerdown','pointermove','pointerup'][phase],{
                pointerId:id+5,pointerType:'touch',clientX:x,clientY:y,isPrimary:id===1,cancelable:true,bubbles:true
            }));
        }
    });
    await until(x=>Math.abs(field()-x)>1,old);
    await until(n=>paints>n,idle);
    const snapshot=await page.evaluate(()=>[field(),paints]);
    // Only the test reads back the two pictures. Composite the UI to include its leader.
    await page.evaluate(()=>{
        const ui=document.querySelector('canvas');
        const copy=document.createElement('canvas');
        copy.width=ui.width;copy.height=ui.height;
        const ctx=copy.getContext('2d');
        const r=gpu.getBoundingClientRect(), scale=ui.width/ui.clientWidth;
        ctx.drawImage(gpu,r.x*scale,r.y*scale,r.width*scale,r.height*scale);
        ctx.drawImage(ui,0,0);
        window.reference=ctx.getImageData(0,0,ui.width,ui.height).data;
    });
    await page.evaluate(()=>{
        window.loss=gl.getExtension('WEBGL_lose_context');
        loss.loseContext();
    });
    await until(()=>gl.isContextLost()&&document.querySelector('canvas').getContext('2d').getImageData(800,600,1,1).data[3]===255);
    const difference=await page.evaluate(()=>{
        const ui=document.querySelector('canvas');
        const fallback=ui.getContext('2d').getImageData(0,0,ui.width,ui.height).data;
        let sum=0;
        for(let i=0;i<fallback.length;i++)sum+=Math.abs(fallback[i]-reference[i]);
        return sum/fallback.length;
    });
    assert(difference<4,'Lost context changed the picture by '+difference+' levels per channel');
    console.log(engine,'mean absolute difference on loss',difference);
    await page.evaluate(()=>loss.restoreContext());
    await until(n=>paints>n&&uploads===2,snapshot[1]);
    assert.equal(await page.evaluate(()=>field()),snapshot[0]);
    await click('Increase');
    await until(()=>uploads===3);
    await page.evaluate(()=>app.destroy());
    assert.deepEqual(errors,[]);
    console.log(engine,'passed');
}finally{await browser.close()}
