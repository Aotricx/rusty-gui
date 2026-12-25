// No network or browser. Exercise the public mount boundary with an isolated host.
import assert from 'node:assert/strict';
import test from 'node:test';
import {setMaxListeners} from 'node:events';
import {keyName,mount} from '../web/host.mjs';

test('a compiled module can supply an idle surface with activity and failure hooks', async t => {
    const global=(name,value)=>{
        const old=Object.getOwnPropertyDescriptor(globalThis,name);
        Object.defineProperty(globalThis,name,{value,configurable:true});
        t.after(()=>old ? Object.defineProperty(globalThis,name,old) : delete globalThis[name]);
    };
    class Node {
        style={}; childNodes=[]; clientWidth=740; clientHeight=500; handlers={};
        append(...nodes){for(const n of nodes){n.parentNode=this;this.childNodes.push(n);}}
        replaceChildren(...nodes){this.childNodes=[];this.append(...nodes);}
        getBoundingClientRect(){return {width:16};}
        getContext(){return {};}
        setAttribute(){} getAttribute(){} contains(){return false;}
        addEventListener(name,fn,{signal}){
            setMaxListeners(64,signal);
            this.handlers[name]=fn;
            signal.addEventListener('abort',()=>delete this.handlers[name]);
        }
    }
    global('document',Object.assign(new Node(),{createElement:()=>new Node()}));
    global('window',new Node());
    global('devicePixelRatio',2);
    global('matchMedia',()=>new Node());
    global('ResizeObserver',class {observe(){} disconnect(){}});
    global('cancelAnimationFrame',()=>{});
    global('requestAnimationFrame',()=>assert.fail('idle paint'));
    global('fetch',()=>assert.fail('unexpected fetch'));
    const root=new Node(), events=[],sizes=[];
    let disposed=0, failed=0, activity=0, send;
    const api={
        memory:{buffer:new ArrayBuffer(80)},rg_buffer:()=>1,rg_route:()=>0,rg_init(){},rg_destroy(){disposed++;},rg_frame:()=>0,
        rg_resize(...args){sizes.push(args);return 0;},
        rg_event(k){events.push(k);if(k===7)throw Error('fixture');return 0;}
    };
    const mod=new WebAssembly.Module(Uint8Array.of(0,97,115,109,1,0,0,0));
    t.mock.method(WebAssembly,'instantiate',async m=>{assert.equal(m,mod);return {exports:api};});
    const surface=await mount(root,mod,{
        compact:w=>w<768, trustedInput:true,
        onActivity(exports,notify){assert.equal(exports,api);activity++;send=notify;},
        onError(error){assert.equal(error.message,'fixture');failed++;}
    });
    assert.deepEqual(sizes,[[740,500,2,1]]);
    assert.equal(activity,1);
    window.handlers.resize();
    assert.equal(sizes.length,1);
    send(28);
    assert.equal(activity,2);
    const element=root.childNodes[0];
    element.handlers.keydown({isTrusted:false,key:'Enter'});
    assert.deepEqual(events,[28]);
    element.handlers.keydown({isTrusted:true,key:'Enter'});
    assert.equal(failed,1);
    assert.equal(disposed,1);
    assert.deepEqual(root.childNodes,[]);
    surface.destroy();
    send(28);
    assert.deepEqual(events,[28,7]);
    assert.equal(disposed,1);
});

test('touchDrag delivers one contact, cancels safely and coasts only vertical releases', async t => {
    const global=(name,value)=>{
        const old=Object.getOwnPropertyDescriptor(globalThis,name);
        Object.defineProperty(globalThis,name,{value,configurable:true});
        t.after(()=>old ? Object.defineProperty(globalThis,name,old) : delete globalThis[name]);
    };
    class Node {
        style={}; childNodes=[]; clientWidth=390; clientHeight=844; handlers={};
        append(...nodes){for(const n of nodes){n.parentNode=this;this.childNodes.push(n);}}
        replaceChildren(...nodes){this.childNodes=[];this.append(...nodes);}
        getBoundingClientRect(){return {left:0,top:0,width:16};}
        getContext(){return {};}
        setAttribute(){} getAttribute(){} contains(){return false;}
        focus(){} hasPointerCapture(){return false;} setPointerCapture(){}
        addEventListener(name,fn,{signal}){
            setMaxListeners(64,signal);
            this.handlers[name]=fn;
            signal.addEventListener('abort',()=>delete this.handlers[name]);
        }
    }
    global('document',Object.assign(new Node(),{createElement:()=>new Node()}));
    global('window',new Node());
    global('devicePixelRatio',2);
    global('matchMedia',()=>new Node());
    global('ResizeObserver',class {observe(){} disconnect(){}});
    const frames=new Map();
    let serial=0;
    global('cancelAnimationFrame',id=>frames.delete(id));
    global('requestAnimationFrame',fn=>{frames.set(++serial,fn);return serial;});
    const events=[];
    const api={
        memory:{buffer:new ArrayBuffer(80)},rg_route:()=>0,rg_init(){},rg_destroy(){},rg_frame:()=>0,
        rg_resize:()=>0,rg_cursor:()=>0,rg_event(...args){events.push(args.slice(0,5));return 1;}
    };
    const mod=new WebAssembly.Module(Uint8Array.of(0,97,115,109,1,0,0,0));
    t.mock.method(WebAssembly,'instantiate',async ()=>({exports:api}));
    const root=new Node();
    const contact=(name,x,y,timeStamp=15)=>root.childNodes[0].childNodes[0].handlers[name]({
        type:name,isPrimary:true,isTrusted:true,pointerId:1,pointerType:'touch',button:0,
        clientX:x,clientY:y,timeStamp,preventDefault(){}
    });
    const take=()=>events.splice(0).map(e=>e.slice(0,3));
    const standard=await mount(root,mod);
    contact('pointerdown',15,220);
    contact('pointermove',120,221);
    contact('pointercancel',120,221);
    assert.deepEqual(take(),[[5,15,220],[4,15,220],[6,15,220]]);
    // Held still, a finger takes hold and carries.
    t.mock.timers.enable({apis:['setTimeout']});
    contact('pointerdown',15,220);
    t.mock.timers.tick(550);
    contact('contextmenu',15,220);
    contact('pointermove',18,221);
    contact('pointermove',80,240);
    contact('pointerup',90,240);
    assert.deepEqual(take(),[[32,15,220],[1,80,240],[3,90,240]]);
    contact('pointerdown',15,220);
    contact('pointerup',15,220);
    t.mock.timers.tick(600);
    assert.deepEqual(take(),[[2,15,220],[3,15,220]],'a tap is no long press');
    t.mock.timers.reset();
    standard.destroy();
    const active=await mount(root,mod,{touchDrag:true});
    contact('pointerdown',15,220);
    assert.deepEqual(take(),[[2,15,220]],'a held finger must arm the widget before release');
    contact('pointerup',15,220);
    assert.deepEqual(take(),[[3,15,220]]);
    contact('pointerdown',15,220);
    contact('pointermove',120,267);
    contact('pointerup',125,268);
    assert.deepEqual(take(),[[2,15,220],[1,120,220],[3,125,220]]);
    assert.equal(frames.size,0);
    contact('pointerdown',180,280);
    contact('pointermove',60,280);
    contact('pointercancel',60,280);
    assert.deepEqual(take(),[[2,180,280],[1,60,280],[3,-1,-1]]);
    contact('pointerdown',180,280);
    contact('pointermove',190,200,45);
    contact('pointerup',190,200,50);
    assert.deepEqual(take(),[[2,180,280],[1,180,200],[3,180,200],[5,180,280]]);
    assert.equal(frames.size,1);
    const [id,coast]=[...frames][0];
    frames.delete(id);coast(performance.now()+16);
    assert.equal(events[0][0],4);
    assert.ok(events[0][4]>0);
    contact('pointerdown',160,230);
    contact('pointercancel',160,230);
    assert.deepEqual(events.map(e=>e[0]),[4,6,2,3]);
    assert.equal(frames.size,0);
    active.destroy();
});

test('a shortcut with Option on a Mac is the letter on the key', () => {
    const press=(key,code,held={})=>keyName({key,code,...held});
    const both={altKey:true,metaKey:true};
    assert.equal(press('†','KeyT',both),'t');
    assert.equal(press('Dead','KeyN',both),'n');
    assert.equal(press('¡','Digit1',both),'1');
    // A keyboard with other letters on its keys says which one it was.
    assert.equal(press('y','KeyZ',both),'y');
    assert.equal(press('ArrowDown','ArrowDown',both),'ArrowDown');
    // Without Command the sign is what the person types.
    assert.equal(press('†','KeyT',{altKey:true}),'†');
});
