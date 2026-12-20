// Test the actual optimized module in a separate JS engine host without a DOM.
import { readFileSync } from 'node:fs';
import assert from 'node:assert/strict';
const module = new WebAssembly.Module(readFileSync(process.argv[2]));
const decoder = new TextDecoder('utf-8', {fatal:true});
const encoder = new TextEncoder();
let calls = 0;
const api = new WebAssembly.Instance(module, {env:{
    rg_measure(ptr,len,size) {
        ++calls;
        return [...decoder.decode(new Uint8Array(api.memory.buffer,ptr,len))].length * size * 0.53;
    },
    rg_now_ms:()=>performance.now(),rg_wake_after:()=>{},
    rg_epoch_days:()=>Math.floor(Date.now()/86400000)
}}).exports;
function send(text, dest=api.rg_buffer){
    const bytes = encoder.encode(text);
    const ptr=dest(bytes.length);new Uint8Array(api.memory.buffer,ptr,bytes.length).set(bytes);
}
function nodes(){
    return JSON.parse(decoder.decode(new Uint8Array(api.memory.buffer,api.rg_access(),api.rg_access_size())));
}
function press(label){
    const n = nodes().find(n=>n.label===label && n.interactive);
    assert(n,label);
    for(const k of [2,3])api.rg_event(k,n.x+n.w/2,n.y+n.h/2,0,0,0);
    api.rg_frame();
}
for (const compact of [0,1]) for (const dark of [0,1]) {
    for(const page of ['themes','controls','surfaces','data','overlays','composers','files','calendar','email','runs']){
        send(page,api.rg_route);
        api.rg_init(dark,1);
        api.rg_resize(compact?390:1200,844,2,compact);
        assert(api.rg_frame() & 2);
        const scene = new DataView(api.memory.buffer,api.rg_data(),api.rg_size());
        let i=4;
        for(;i<scene.byteLength;){
            const word=n=>scene.getUint32(i+4*n,true);
            assert(word(0)>=1 && word(0)<=6);
            assert(word(1)>=96 && word(1)%4===0);
            if(word(0)===3)assert(word(22)<=word(1)-96);
            if(word(0)===6){
                const id=scene.getFloat32(i+84,true);
                assert.equal(word(22)*word(23)*4,id?api.rg_texture_size(id):word(1)-96);
                if(id){assert(api.rg_texture(id));assert.equal(word(1),96);}
            }
            i+=word(1);
        }
        assert.equal(i,scene.byteLength);
        const old=calls;
        assert.equal(api.rg_frame() & 2,0);
        assert.equal(calls,old);
        assert(nodes().length>5);
        press(dark?'Light mode':'Dark mode');
        assert(nodes().some(n=>n.label===(dark?'Dark mode':'Light mode')));
        if(page==='runs'){
            assert(nodes().some(n=>n.label==='Research' && n.description?.includes('Running')));
            press('Expand view');
            press('Research');
            assert(nodes().some(n=>n.label==='Research'&&n.interactive));
            press('Controls view');
            press('Retry Tests');
            assert(nodes().some(n=>n.label==='Stop Tests' && n.interactive));
        }
        if(page==='controls' && !compact){
            press('Search tabs');
            send('sket'); api.rg_event(9,0,0,0,0,0);
            assert(api.rg_frame()&8);
            assert(nodes().some(n=>n.label==='Sketch'));
            send('Enter');api.rg_event(7,0,0,0,0,0);api.rg_frame();
            assert(nodes().some(n=>n.label==='Close Sketch'));
        }
        api.rg_destroy();
    }
}
console.log('40 WASM gallery cases passed');
