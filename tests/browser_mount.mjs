// No network or browser. Exercise the public mount boundary with an isolated host.
import assert from 'node:assert/strict';
import test from 'node:test';
import {setMaxListeners} from 'node:events';
import {mount} from '../web/host.mjs';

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
