// Test the actual optimized module in a separate JS engine host without a DOM.
import { readFileSync } from 'node:fs';
import assert from 'node:assert/strict';
import { gzipSync } from 'node:zlib';
const module = new WebAssembly.Module(readFileSync(process.argv[2]));
const decoder = new TextDecoder('utf-8', {fatal:true});
const encoder = new TextEncoder();
let calls = 0;
const letters = new Set();
const api = new WebAssembly.Instance(module, {env:{
    rg_measure(ptr,len,size) {
        ++calls;
        return [...decoder.decode(new Uint8Array(api.memory.buffer,ptr,len))].length * size * 0.53;
    },
    rg_now_ms:()=>performance.now(),rg_wake_after:()=>{},
    rg_epoch_days:()=>Math.floor(Date.now()/86400000),rg_epoch_ms:()=>Date.now(),
    // No files, films or fonts here: a film goes on opening, and a letter is a black box.
    rg_request:()=>{},rg_scene3d:()=>0,rg_media:()=>0,
    rg_letter(letter,face,em,left,above,width,height,out){
        if(out)letters.add(String.fromCodePoint(letter));
        if(out)new Uint8Array(api.memory.buffer,out,width*height).fill(255);
        return em*0.53;
    }
}}).exports;
function send(text, dest=api.rg_buffer){
    const bytes = encoder.encode(text);
    const ptr=dest(bytes.length);new Uint8Array(api.memory.buffer,ptr,bytes.length).set(bytes);
}
function nodes(){
    return JSON.parse(decoder.decode(new Uint8Array(api.memory.buffer,api.rg_access(),api.rg_access_size())));
}
function find(label,role){
    const item=nodes().find(n=>n.label===label && (!role || n.role===role));
    assert(item,'Missing '+(role||'node')+' '+label);
    return item;
}
function press(label,role){
    const n = nodes().find(n=>n.label===label && n.interactive && (!role || n.role===role));
    assert(n,label);
    for(const k of [2,3])api.rg_event(k,n.x+n.w/2,n.y+n.h/2,0,0,0);
    api.rg_frame();
}
function key(name){
    for(const event of [7,8]){send(name);api.rg_event(event,0,0,0,0,0);}
    api.rg_frame();
}
function checkDesktop(){
    press('Laser');
    press('Pause');
    assert(find('Next target').disabled);
    press('Resume');
    press('Take control');
    find('You pointer');
    press('Local demo desktop');
    assert(nodes().some(n=>n.role==='Status' && n.label.includes('%')));
    press('Hand back');
    find('Nova pointer');
    press('Stop');
    assert(!nodes().some(n=>n.label==='Pause'));
    press('Restart');
    press('Next target');
    find('Target · Exports');
}
function checkCode(compact){
    const thread=()=>nodes().find(n=>n.label.includes('Review saved places'));
    assert(thread()?.label.includes('Unread'));
    press(thread().label);
    assert(thread().selected && !thread().label.includes('Unread'));
    if(compact){
        // Compact layout stacks the review below the thread tree.
        const title=find('File changes');
        api.rg_event(4,title.x+title.w/2,title.y+title.h/2,0,title.y,0);
        api.rg_frame();
    }
    const mark='Reviewed src/places.rs';
    const disclosure=()=>nodes().find(n=>n.label.startsWith('src/places.rs '));
    assert(disclosure()?.expanded);
    assert(nodes().some(n=>n.label.includes('sort_by_key')));
    press(mark);
    assert(find(mark).checked && !disclosure().expanded);
    key('ArrowRight');
    assert(disclosure().expanded);
    key(' ');
    assert(!find(mark).checked);
}
function checkBrowser(compact){
    press('Up one folder');
    find('Workspace','Group');
    if(compact)press('Folders');
    press('Atlas','TreeItem');
    find('Workspace/Atlas','Group');
    const image='Lagoon.png';
    const option=()=>find(image,'ListBoxOption');
    const height=option().h;
    press('List view');
    assert(option().h<height,'List rows should be shorter than grid tiles');
    press('Grid view');
    assert.equal(option().h,height);
    press(image,'ListBoxOption');
    // A tap opens it. A mouse selects it first.
    if(!compact)assert(option().selected);
    if(compact)press('Close preview');
    if(compact && find('Open','Button').y+find('Open','Button').h>844){
        // A short viewport can put the footer below the fold. Scroll the surrounding page
        // using the breadcrumb, which lies outside the inner file viewport.
        const crumb=find('Atlas','Button');
        api.rg_event(4,crumb.x+crumb.w/2,crumb.y+crumb.h/2,0,crumb.y,0);
        api.rg_frame();
    }
    press('Open');
    assert.equal(find('Image zoom').value,'1.0×');
    press('Zoom in');
    assert.equal(find('Image zoom').value,'1.5×');
    press('Close preview');
    assert(option().selected);
    key('Enter');
    find('Close preview');
    key('Escape');
    assert(option().selected);
}
// What the page sends for a finger that is held, and then moves or lets go.
function checkHeld(){
    api.rg_event(4,8,600,0,10000,0);api.rg_frame();
    const card=find('harbor-at-dusk.png');
    const x=card.x+card.w/2,y=card.y+card.h/2;
    assert(api.rg_event(32,x,y,0,0,0)&1);
    api.rg_frame();
    const copy=find('Copy','MenuItem');
    api.rg_event(1,copy.x+copy.w/2,copy.y+copy.h/2,0,0,0);
    api.rg_event(3,copy.x+copy.w/2,copy.y+copy.h/2,0,0,0);
    api.rg_frame();
    assert(nodes().some(n=>n.label.includes('copy')&&n.label.includes('You chose')));
}
if (process.argv[3] === 'workplace') {
    for (const compact of [0,1]) for (const dark of [0,1]) {
        api.rg_init(dark,1);
        api.rg_resize(compact ? 390 : 1200,844,2,compact);
        assert(api.rg_frame() & 2);
        press('Skip');
        press('Write a mail');
        find('Subject');
        api.rg_resize(compact ? 1200 : 390,844,2,1-compact);
        api.rg_frame();
        find('Subject');
        press('Throw this draft away');
        find('Search in this folder');
    }
    console.log('Workplace opens, composes and resizes in both modes');
    process.exit(0);
}
// In a guide on a phone a sample is as high as what it shows, and only the page scrolls.
function checkFit(page){
    send('fit/'+page,api.rg_route);
    api.rg_init(0,1);
    let height=320;
    for(let n=0;n<4;n++){api.rg_resize(356,height,2,1);api.rg_frame();height=api.rg_fit(356);}
    assert(height>=200&&height<=2000,page+' is '+height+' high');
    api.rg_resize(356,height,2,1);api.rg_frame();
    assert.equal(api.rg_fit(356),height,page+' is not at rest');
    assert.equal(api.rg_event(4,100,100,0,200,0)&1,0,page+' scrolls inside the page');
}
const all=['themes','controls','surfaces','data','overlays','composers','files','calendar','email','runs','desktop','code','browser','characters','workbench','media','voice','figures','fields','guides','studio','agents','charts','scenes','scene3d','parts','booking','craft','film','day','desks-records','desks-plan','desks-inspect','desks-sheetcalc','desks-shifts','desks-pivot','desks','glance','glance-body','glance-home','glance-time','glance-free','glance-work','glance-daily','glance-watch','glance-science','glance-music','glance-play','glance-field','glance-worlds','glance-updates','glance-board'];
// The program may hold one part of the gallery, see examples/gallery/sections.rs.
const part=process.argv[3];
const table=readFileSync(new URL('../examples/gallery/sections.rs',import.meta.url),'utf8').split('PARTS:')[1].split('];')[0];
const parts=[...table.matchAll(/"(\w+)",\s*&\[([^\]]*)\]/g)].map(([,name,list])=>[name,[...list.matchAll(/[\w-]+/g)].map(m=>m[0])]);
const home=page=>parts.find(([,list])=>list.includes(page))?.[0]??parts.find(([,list])=>list.includes(page.split('-')[0]))?.[0]??'base';
assert(!part||parts.some(([name])=>name===part),'No part '+part);
const pages=all.filter(page=>!part||home(page)===part);
// Guides and the tabbed gallery load one part at a time. The single portable.wasm is for
// tests and local or self-hosted viewing. Raise a limit only for something worth it.
const weight=gzipSync(readFileSync(process.argv[2]),{level:9}).length/1e6, most=part?1.9:4.2;
assert(weight<=most,`${process.argv[2]} is ${weight.toFixed(2)} MB compressed, more than ${most}`);
let cases=0;
for (const compact of [0,1]) for (const dark of [0,1]) {
    for(const page of pages){
        send(page,api.rg_route);
        api.rg_init(dark,1);
        api.rg_resize(compact?390:1200,844,2,compact);
        assert(api.rg_frame() & 2);
        const scene = new DataView(api.memory.buffer,api.rg_data(),api.rg_size());
        let i=4;
        for(;i<scene.byteLength;){
            const word=n=>scene.getUint32(i+4*n,true);
            assert(word(0)>=1 && word(0)<=8);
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
        // The words on the rim of the sticker turn, so they are painted with letters of the page.
        if(page==='film')for(const c of 'FILM')assert(letters.has(c),'Missing letter '+c);
        if(page==='media'){
            // The document is read in turns between the frames. On a phone it is below the fold.
            const down=()=>{if(compact)for(let n=0;n<4;n++)api.rg_event(4,8,600,0,400,0);api.rg_frame();};
            down();
            for(let n=0;n<4000 && !nodes().some(n=>n.label==='Page 1 of 6');n++){api.rg_event(28,0,0,0,0,0);api.rg_frame();}
            find('Page 1 of 6','Group');
            find('Search','Button');
            if(compact)for(let n=0;n<4;n++)api.rg_event(4,8,600,0,-400,0);
            for(let n=0;n<200 && api.rg_frame()&2;n++);
        }
        // The photographs of this page go to the browser over a few frames.
        if(page==='scenes')for(let n=0;n<8 && api.rg_frame()&2;n++);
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
            // On a phone the third run is below the fold.
            if(compact){api.rg_event(4,195,700,0,300,0);api.rg_frame();}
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
        if(page==='desktop')checkDesktop();
        if(page==='code')checkCode(compact);
        if(page==='browser')checkBrowser(compact);
        if(page==='fields')checkHeld();
        api.rg_destroy();
        cases++;
    }
}
for(const page of pages.filter(p=>!['booking','film','day'].includes(p))){checkFit(page);api.rg_destroy();cases++;}
console.log(cases+' WASM gallery cases passed');
