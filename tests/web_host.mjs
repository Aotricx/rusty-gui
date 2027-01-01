// No network or browser. A small fake DOM drives the browser host modules.
import assert from 'node:assert/strict';
import test from 'node:test';
import {readFileSync} from 'node:fs';
import {setMaxListeners} from 'node:events';
import {mount} from '../web/host.mjs';
import {accessibility} from '../web/access.mjs';
import {font,renderer} from '../web/scene.mjs';

function dom(t, platform='Linux x86_64') {
    const global=(name,value)=>{
        const old=Object.getOwnPropertyDescriptor(globalThis,name);
        Object.defineProperty(globalThis,name,{value,configurable:true,writable:true});
        t.after(()=>old ? Object.defineProperty(globalThis,name,old) : delete globalThis[name]);
    };
    class Node {
        style={}; dataset={}; attributes={}; childNodes=[]; handlers={};
        clientWidth=740; clientHeight=500; textContent='';
        // A detached element has no scrolling box. A browser ignores these writes.
        get scrollTop(){return this.top??0;}
        set scrollTop(y){if(this.parentNode)this.top=y;}
        append(...nodes){for(const n of nodes)this.insertBefore(n,null);}
        insertBefore(n,at){
            n.remove();n.parentNode=this;
            this.childNodes.splice(at?this.childNodes.indexOf(at):this.childNodes.length,0,n);
        }
        remove(){
            const all=this.parentNode?.childNodes;
            if(all)all.splice(all.indexOf(this),1);
            this.parentNode=null;
        }
        get firstChild(){return this.childNodes[0]??null;}
        get nextSibling(){const all=this.parentNode.childNodes;return all[all.indexOf(this)+1]??null;}
        replaceChildren(...nodes){for(const n of [...this.childNodes])n.remove();this.append(...nodes);}
        getBoundingClientRect(){return {left:0,top:0,width:16};}
        getContext(){
            // Keeps what is assigned, and measures a string as wide as the font in use.
            const state={canvas:this,measureText(){return {width:this.font.length};}};
            return new Proxy(state,{get:(target,name)=>name in target?target[name]:()=>{}});
        }
        setAttribute(name,value){this.attributes[name]=String(value);}
        getAttribute(name){return this.attributes[name]??null;}
        hasAttribute(name){return name in this.attributes;}
        removeAttribute(name){delete this.attributes[name];}
        contains(){return false;}
        setSelectionRange(from,to){this.selectionStart=from;this.selectionEnd=to;}
        focus(){document.activeElement=this;}
        addEventListener(name,fn,options={}){
            if(options.signal)setMaxListeners(64,options.signal);
            this.handlers[name]=fn;
        }
    }
    const written=[];
    global('document',Object.assign(new Node(),{createElement:()=>new Node()}));
    global('window',new Node());
    global('devicePixelRatio',1);
    const media=new Node();
    // Only an iPhone is touched here.
    media.matches=platform==='iPhone';
    global('matchMedia',()=>media);
    global('getComputedStyle',()=>new Proxy({},{get:()=>'0px'}));
    global('ResizeObserver',class {observe(){} disconnect(){}});
    global('cancelAnimationFrame',()=>{});
    global('requestAnimationFrame',()=>1);
    global('navigator',{platform,maxTouchPoints:platform==='iPhone'?5:0,clipboard:{writeText:async s=>{written.push(s);}}});
    return {Node,written,media};
}

// `reply(kind)` is what the fake module answers to each event.
async function fixture(t, reply=()=>0, options={}, platform, extra={}, snapshot, made=()=>{}) {
    const {Node,written,media}=dom(t,platform);
    const events=[], memory={buffer:new ArrayBuffer(4<<20)};
    made({events,memory});
    let clip=0, length=0;
    const api={
        memory,rg_route:()=>0,rg_init(){},rg_destroy(){},rg_frame:()=>0,rg_resize:()=>0,
        rg_cursor:()=>0,
        rg_buffer(n){length=n;return 8;},
        rg_clip:()=>1<<21,rg_clip_size:()=>clip,
        rg_event(kind,x,y,a,b,mods){
            const text=new TextDecoder().decode(new Uint8Array(memory.buffer,8,length));
            events.push({kind,mods,length,text});length=0;return reply(kind,x,y);
        },
        ...extra
    };
    const setClip=text=>{
        const bytes=new TextEncoder().encode(text);
        new Uint8Array(memory.buffer,1<<21,bytes.length).set(bytes);clip=bytes.length;
    };
    if(snapshot)new Uint8Array(memory.buffer,1<<20,snapshot.length).set(snapshot);
    let imports;
    t.mock.method(WebAssembly,'instantiate',async(_,given)=>{imports=given;return {exports:api};});
    const mod=new WebAssembly.Module(Uint8Array.of(0,97,115,109,1,0,0,0));
    const root=new Node();
    const app=await mount(root,mod,options);
    const surface=root.childNodes[0];
    const [canvas,tree,editor,help]=surface.childNodes;
    const press=(key,more={})=>{
        let prevented=false;
        surface.handlers.keydown({isTrusted:true,key,target:canvas,preventDefault(){prevented=true;},...more});
        return prevented;
    };
    return {app,root,surface,canvas,tree,editor,help,events,press,setClip,written,media,memory,imports};
}
const kinds=events=>events.splice(0).map(e=>e.kind);

test('on a Mac only Command keeps C, V and X for the browser', async t => {
    const f=await fixture(t,()=>1,{},'MacIntel');
    for(const key of ['c','v','x']) {
        f.press(key,{ctrlKey:true});
        assert.deepEqual(kinds(f.events),[7]);
        f.press(key,{metaKey:true});
        assert.deepEqual(kinds(f.events),[]);
    }
});

test('a typed Ctrl+C is marked on the copy event and empty copies keep the clipboard', async t => {
    const f=await fixture(t,()=>1);
    const copy=()=>{
        const seen={set:[],prevented:false};
        f.surface.handlers.copy({isTrusted:true,preventDefault(){seen.prevented=true;},
            clipboardData:{setData:(type,value)=>seen.set.push(value)}});
        return seen;
    };
    f.press('c',{ctrlKey:true});
    assert.deepEqual(copy(),{set:[],prevented:false});
    assert.deepEqual(f.events.splice(0).map(e=>[e.kind,e.mods]),[[24,2]]);
    // A copy from a menu carries no chord.
    f.setClip('chosen');
    assert.deepEqual(copy(),{set:['chosen'],prevented:true});
    assert.deepEqual(f.events.splice(0).map(e=>[e.kind,e.mods]),[[24,0]]);
});

// Firefox tells the body of a copy while the picture has the keyboard, since nothing on the page is
// marked. Left to itself it copies stray words of the page.
test('a copy that the browser tells the page about belongs to the application with the keyboard', async t => {
    const f=await fixture(t,()=>1);
    f.setClip('chosen');
    const copy=()=>{
        const seen={set:[],prevented:false};
        globalThis.document.handlers.copy?.({isTrusted:true,target:globalThis.document.body,preventDefault(){seen.prevented=true;},
            clipboardData:{setData:(type,value)=>seen.set.push(value)}});
        return seen;
    };
    globalThis.document.activeElement=f.canvas;
    assert.deepEqual(copy(),{set:['chosen'],prevented:true});
    assert.deepEqual(kinds(f.events),[24]);
    // What is marked beside the application is the page's.
    globalThis.document.activeElement={};
    assert.deepEqual(copy(),{set:[],prevented:false});
    assert.deepEqual(kinds(f.events),[]);
});

test('a widget copy during a press reaches the system clipboard', async t => {
    const f=await fixture(t,kind=>kind===7?17:0);
    f.setClip('from a button');
    f.press('Enter');
    assert.deepEqual(f.written,['from a button']);
});

// What the page sends for each step of a person. `editing_traces.rs` gives the same to every editor.
test('the page sends what every editor is tried with', async t => {
    const table=JSON.parse(readFileSync(new URL('./fixtures/editing.json',import.meta.url)));
    for(const {name,web,send} of table.filter(trace=>trace.web))await t.test(name,async t=>{
        const f=await fixture(t), {handlers}=f.editor;
        const put=(inputType,data,whole)=>{
            let kept=true;
            handlers.beforeinput({inputType,data,cancelable:true,preventDefault(){kept=false;}});
            if(kept){f.editor.value=whole;handlers.input({});}
        };
        const steps={
            // The application knows the selection, so nothing is sent for it here.
            select:(from,to)=>f.events.push({kind:34,text:'',place:[from,to]}),
            type:letter=>put('insertText',letter,letter),
            erase:()=>f.press('Backspace'),
            key:key=>f.press(key,{shiftKey:true}),
            hear:words=>put('insertReplacementText',words,words),
            start:()=>handlers.compositionstart({}),
            mark:data=>handlers.compositionupdate({data}),
            end:data=>handlers.compositionend({data}),
            leave:()=>f.surface.handlers.focusout({})
        };
        f.events.splice(0);
        for(const [step,...rest] of web)steps[step](...rest);
        const sent=f.events.map(e=>[e.kind,e.text,...e.place??[0,0],e.mods??0]);
        assert.deepEqual(sent,send.map(([kind,text='',x=0,y=0,mods=0])=>[kind,text,x,y,mods]));
    });
});

test('a word that a tap accepted does not come again from the browser', async t => {
    const snapshot=new TextEncoder().encode(JSON.stringify([item(1,{role:'TextBox',label:'City',focused:true})]));
    let session=1, frame;
    const f=await fixture(t,()=>2,{},undefined,{
        rg_frame:()=>2|8,rg_data:()=>16,rg_size:()=>4,rg_access_revision:()=>0,rg_editor_kind:()=>0,rg_caret:()=>0,
        rg_access:()=>1<<20,rg_access_size:()=>snapshot.length,rg_editor_id:()=>session
    },snapshot);
    globalThis.requestAnimationFrame=fn=>{frame=fn;return 1;};
    f.editor.blur=()=>{document.activeElement=null;f.editor.handlers.compositionend({data:'word'});};
    f.editor.focus();
    const {handlers}=f.editor;
    handlers.compositionstart({});
    handlers.compositionupdate({data:'word'});
    f.events.splice(0);
    // Rust accepted the word at the press, and says so with a new session.
    session=2;
    f.surface.handlers.focusin({relatedTarget:null});
    frame(0);
    assert.equal(document.activeElement,f.editor);
    handlers.compositionupdate({data:'words'});
    assert.deepEqual(kinds(f.events).filter(kind=>kind>8&&kind<14),[]);
    handlers.compositionstart({});
    handlers.compositionupdate({data:'x'});
    handlers.compositionend({data:'xy'});
    assert.deepEqual(f.events.map(e=>[e.kind,e.text]).filter(([kind])=>kind>8&&kind<14),[[10,''],[11,'x'],[12,'xy']]);
});

// Speech arrives as whole words, and a phone changes the last ones as it understands more.
test('words a phone hears and then changes stand in the text once', async t => {
    const f=await fixture(t), e=f.editor;
    let words='';
    const read=()=>{
        for(const event of f.events.splice(0)){
            if(event.kind===9)words+=event.text;
            if(event.kind===7&&event.text==='Backspace')words=words.slice(0,-1);
        }
        return words;
    };
    const insert=(data,whole)=>{
        let kept=true;
        e.handlers.beforeinput({inputType:'insertText',data,cancelable:true,preventDefault(){kept=false;}});
        if(!kept)return;
        e.value=whole;
        e.handlers.input({});
    };
    e.value='';
    insert('Fix the','Fix the');
    assert.equal(read(),'Fix the');
    insert('Fix the parse','Fix the parse');
    insert('Fix the parser','Fix the parser');
    insert('.','Fix the parser.');
    assert.equal(read(),'Fix the parser.');
    // The phone takes a word back before it puts the right one there.
    e.handlers.beforeinput({inputType:'deleteContentBackward',cancelable:true,preventDefault(){assert.fail('the phone deletes it');}});
    e.value='Fix the ';
    e.handlers.input({});
    insert('parsers','Fix the parsers');
    assert.equal(read(),'Fix the parsers');
    // A key, a finger or leaving the page ends it: the text may be elsewhere now.
    f.press(' ');
    assert.equal(e.value,'');
    insert('a','a');
    assert.equal(read(),'Fix the parsers a');
    insert('later words','later words');
    f.surface.handlers.focusout({relatedTarget:null});
    assert.equal(e.value,'');
});

test('the hidden editor never capitalises or corrects', async t => {
    const f=await fixture(t);
    assert.equal(f.editor.autocapitalize,'off');
    assert.equal(f.editor.getAttribute('autocorrect'),'off');
    assert.equal(f.editor.spellcheck,false);
});

// A phone with a field that has the focus. `write` is what the application did to its text.
async function writes(t, kind, text='') {
    const snapshot=new TextEncoder().encode(JSON.stringify([item(1,{role:'TextBox',label:'Message',focused:true})]));
    let words=text, at=text.length, from=text.length, memory, f0;
    const sent=[];
    const f=await fixture(t,(k,x,y)=>{
        const data=f0.events.at(-1).text;
        sent.push(k===34?[k,x,y]:k===9?[k,data]:[k]);
        if(k===34)[from,at]=[x,y];
        if(k===9){words=words.slice(0,from)+data+words.slice(at);from=at=from+data.length;}
        if(k===7&&data==='Backspace'){if(from===at)from--;words=words.slice(0,from)+words.slice(at);at=from;}
        return 0;
    },{},'iPhone',{
        rg_frame:()=>2|8,rg_data:()=>16,rg_size:()=>4,rg_access_revision:()=>0,rg_editor_kind:()=>kind,rg_caret:()=>0,
        rg_access:()=>1<<20,rg_access_size:()=>snapshot.length,rg_insets:(...room)=>{sent.push(['room',room[4]]);return 0;},
        rg_document:()=>{new Uint8Array(memory.buffer,1<<19,words.length).set(new TextEncoder().encode(words));return 1<<19;},
        rg_document_size:()=>words.length,rg_selection:end=>end?at:from
    },snapshot,made=>{f0=made;memory=made.memory;});
    f.editor.focus();
    f.editor.handlers.focus({});
    sent.length=0;
    const native=(type,data,whole)=>{
        let kept=true;
        f.editor.handlers.beforeinput({inputType:type,data,cancelable:true,preventDefault(){kept=false;}});
        if(!kept)return false;
        Object.assign(f.editor,{value:whole,selectionStart:whole.length,selectionEnd:whole.length});
        f.editor.handlers.input({});
        return true;
    };
    return {...f,sent,native,words:()=>words,select(a,b){[from,at]=[a,b];}};
}

test('an iPhone corrects what is written in a message', async t => {
    const f=await writes(t,2);
    assert.equal(f.editor.autocapitalize,'sentences');
    assert.equal(f.editor.getAttribute('autocorrect'),'on');
    assert.ok(f.native('insertText','T','T'),'the phone writes itself, or it forgets the word');
    assert.ok(f.native('insertText','eh','Teh'));
    assert.ok(f.native('insertReplacementText','The','The'));
    assert.ok(f.native('insertText',' ','The '));
    assert.equal(f.words(),'The ');
    // Backspace takes the corrected word back.
    assert.equal(f.press('Backspace'),false);
    assert.ok(f.native('deleteContentBackward',null,'The'));
    assert.equal(f.words(),'The');
    // The space bar moves the caret.
    Object.assign(f.editor,{selectionStart:1,selectionEnd:1});
    document.handlers.selectionchange({});
    assert.deepEqual(f.sent.at(-1),[34,1,1]);
});

test('an iPhone changes no commands, and replaces marked words', async t => {
    const code=await writes(t,3,'ls');
    assert.equal(code.editor.autocapitalize,'off');
    assert.equal(code.editor.getAttribute('autocorrect'),'off');
    assert.equal(code.editor.value,'');
    const f=await writes(t,1,'one two');
    assert.equal(f.editor.value,'one two');
    f.select(4,7);
    f.editor.handlers.focus({});
    assert.equal(f.editor.value,'');
    assert.equal(f.native('insertText','x','x'),false);
    assert.equal(f.words(),'one x');
});

test('the application ends above the keyboard of an iPhone however it is held', async t => {
    const page={clientHeight:812,scrollHeight:812}, view=Object.assign(new EventTarget(),
        {height:443,width:402,offsetTop:0,scale:1});
    view.handlers={};
    view.addEventListener=(name,fn)=>{view.handlers[name]=fn;};
    Object.defineProperty(globalThis,'visualViewport',{value:view,configurable:true});
    t.after(()=>delete globalThis.visualViewport);
    const f=await writes(t,2);
    document.documentElement=page;
    let bottom=812;
    f.surface.getBoundingClientRect=()=>({bottom,left:0,top:0,width:402});
    const room=()=>{view.handlers.resize({});return f.sent.findLast(s=>s[0]==='room')?.[1];};
    assert.equal(room(),369);
    // Turned, it tells only of the bar above the keys, which hid the words.
    Object.assign(page,{clientHeight:402,scrollHeight:402});
    Object.assign(view,{height:334,width:874});
    bottom=402;
    assert.equal(room(),249);
    // On the way back it is small both ways. Without room the field would go, and its keyboard too.
    Object.assign(page,{clientHeight:402,scrollHeight:402});
    Object.assign(view,{height:272,width:402});
    assert.equal(room(),0);
    Object.assign(page,{clientHeight:812,scrollHeight:812});
    Object.assign(view,{height:744,width:402});
    bottom=812;
    assert.equal(room(),374);
    // It moves the page to the field as well. Nothing else would bring it back.
    let top;
    window.scrollY=62;
    window.scrollTo=(x,y)=>{top=y;};
    window.handlers.scroll({});
    assert.equal(top,0);
    top=undefined;
    page.scrollHeight=2000;
    window.handlers.scroll({});
    assert.equal(top,undefined,'a page to scroll stays where it is');
});

test('the mouse events iOS sends after a tap leave the focus alone', async t => {
    const f=await fixture(t);
    const outside={}, send=(name,target)=>{
        let prevented=false;
        window.handlers[name]?.({isTrusted:true,target,preventDefault(){prevented=true;}});
        return prevented;
    };
    // The keyboard may have shrunk the application by then, so they can land beside it.
    send('pointerdown',f.canvas);
    assert.equal(send('mousedown',f.canvas),true);
    assert.equal(send('mousedown',outside),true);
    // A press elsewhere on the page keeps its default action.
    assert.equal(send('pointerdown',outside),false);
    assert.equal(send('mousedown',outside),false);
    f.app.destroy();
});

test('Escape twice then Tab leaves a widget that takes both keys', async t => {
    const f=await fixture(t,()=>1);
    assert.match(f.help.textContent,/Escape twice/);
    f.press('Escape');
    assert.equal(f.press('Tab'),true,'one handled Escape still belongs to the widget');
    f.press('Escape');f.press('Escape');
    f.press('Shift',{shiftKey:true});
    f.events.length=0;
    assert.equal(f.press('Tab',{shiftKey:true,target:f.editor}),false);
    assert.deepEqual(f.events,[]);
    assert.equal(document.activeElement,f.canvas);
});

test('a module that traps again on teardown still reports the first failure', async t => {
    let reported;
    const f=await fixture(t,kind=>{if(kind===7)throw Error('first');return 0;},
        {onError:error=>{reported=error.message;}},undefined,
        {rg_destroy(){throw Error('second');}});
    f.press('a');
    assert.equal(reported,'first');
    assert.deepEqual(f.root.childNodes,[]);
});

test('large pastes are sent in pieces and oversized ones are reported', async t => {
    const refused=[];
    const f=await fixture(t,()=>0,{onInputRejected:(kind,bytes)=>refused.push([kind,bytes])});
    const paste=text=>f.surface.handlers.paste({isTrusted:true,preventDefault(){},
        clipboardData:{getData:()=>text}});
    paste('a'.repeat((1<<20)+1));
    assert.deepEqual(f.events.splice(0).map(e=>[e.kind,e.length]),[[29,1<<20],[23,1]]);
    paste('a'.repeat((16<<20)+1));
    assert.deepEqual(f.events,[]);
    assert.deepEqual(refused,[[23,(16<<20)+1]]);
});

const item=(id,more={})=>({id,role:'Button',label:'b'+id,value:'',x:0,y:0,w:1,h:1,interactive:true,...more});

test('mirrored nodes follow the snapshot order and keep focus', t => {
    const {Node}=dom(t);
    const tree=new Node(), sync=accessibility(tree,()=>{});
    const labels=()=>tree.childNodes.map(n=>n.getAttribute('aria-label'));
    sync([item(1),item(3)]);
    tree.childNodes[1].focus();
    const focused=document.activeElement;
    sync([item(1),item(2),item(3)]);
    assert.deepEqual(labels(),['b1','b2','b3']);
    assert.equal(document.activeElement,focused);
    sync([item(3),item(1)]);
    assert.deepEqual(labels(),['b3','b1']);
});

test('mirrored ranges, pressed state and terminals are described', t => {
    const {Node}=dom(t);
    const tree=new Node(), sync=accessibility(tree,()=>{});
    sync([
        item(1,{role:'Slider',value:'20%',now:20,min:0,max:80}),
        item(2,{pressed:'mixed',selected:false}),
        item(3,{role:'Terminal',value:'$ ls'})
    ]);
    const [slider,toggle,terminal]=tree.childNodes;
    assert.deepEqual(['now','min','max','text'].map(n=>slider.getAttribute('aria-value'+n)),['20','0','80','20%']);
    assert.equal(toggle.getAttribute('aria-pressed'),'mixed');
    // A button has no such state on the web.
    assert.equal(toggle.getAttribute('aria-selected'),null);
    assert.equal(terminal.getAttribute('aria-live'),'off');
    sync([item(4,{selected:true})]);
    assert.equal(tree.childNodes[0].getAttribute('aria-pressed'),'true');
});

// The elements as `role name` with what is inside of them.
const shape=el=>el.childNodes.filter(n=>!n.dataset.stays).map(n=>{
    const inside=shape(n), says=[n.getAttribute('role'),n.getAttribute('aria-label')??n.textContent].filter(Boolean).join(' ');
    return inside.length?[says,inside]:says;
});

test('a screen reader finds what belongs together, and hears nothing twice', t => {
    const {Node}=dom(t);
    const tree=new Node(), sync=accessibility(tree,()=>{});
    const inert=(id,role,label,more)=>item(id,{role,label,interactive:false,...more});
    sync([
        inert(1,'Group','',{}),
        inert(2,'Heading(1)','Chats',{in:1}),
        inert(3,'List','Active',{in:1}),
        item(4,{role:'ListItem',label:'Fix the parser',in:3}),
        inert(5,'StaticText','Fix the parser',{in:4,hush:true}),
        // A browser hides what is inside of a button, so this one comes after it.
        item(6,{label:'Archive',in:4}),
        inert(7,'StaticText','2 min ago',{in:3}),
        item(8,{role:'Tab',label:'More',selected:true}),
        item(9,{role:'ListBoxOption',label:'Alone',selected:true}),
        inert(10,'TextBox','Name',{value:'Ada',required:true,hint:'Your name',interactive:true})
    ]);
    assert.deepEqual(shape(tree),['heading Chats',['list Active',['button Fix the parser','button Archive','2 min ago']],
        'tab More','button Alone','textbox Name']);
    const [,,,alone,name]=tree.childNodes;
    assert.equal(alone.getAttribute('aria-pressed'),'true');
    assert.equal(name.getAttribute('aria-placeholder'),'Your name');
    assert.equal(name.getAttribute('tabindex'),null,'standing on a field opens no keyboard');
});

test('a control lies in the same place on the page whatever it is in', t => {
    dom(t);
    const tree=document.createElement(), sync=accessibility(tree,()=>0);
    sync([item(1,{role:'Toolbar',label:'Session',x:10,y:200,w:300,h:50}),item(2,{in:1,x:20,y:210,w:80,h:32}),
        item(3,{role:'Tree',label:'Files',x:10,y:300,w:300,h:200,view:[0,100,400,300]}),
        item(4,{role:'TreeItem',in:3,x:30,y:340,w:200,h:24,view:[0,100,400,300]})]);
    const at=el=>{
        let x=0,y=0;
        for(;el&&el!==tree;el=el.parentNode){x+=parseFloat(el.style.left);y+=Number(el.style.top.replace('px',''));}
        return [x,y];
    };
    assert.deepEqual([1,2,3,4].map(id=>at(sync.element(id))),[[10,200],[20,210],[10,300],[30,340]]);
});

test('a group tells its value beside the controls in it', t => {
    dom(t);
    const tree=document.createElement(), sync=accessibility(tree,()=>0);
    const zoom=value=>sync([item(1,{role:'Toolbar',label:'Image zoom',value}),item(2,{in:1,label:'Zoom in'})]);
    for(const value of ['1.0×','1.5×']){
        zoom(value);
        assert.equal(sync.element(1).getAttribute('aria-description'),value);
    }
});

test('a row of a long list says its place, and one of a tree its level',t=>{
    const {Node}=dom(t);
    const tree=new Node(), sync=accessibility(tree,()=>0);
    const row=(id,role,more)=>({id,role,label:`Row ${id}`,interactive:true,in:1,...more});
    sync([{id:1,role:'Tree',label:'Files'},row(2,'TreeItem',{level:2,place:[3,5000]}),row(3,'TreeItem',{})]);
    const said=id=>['level','posinset','setsize'].map(k=>sync.element(id).getAttribute('aria-'+k));
    assert.deepEqual(said(2),['2','3','5000']);
    assert.deepEqual(said(3),[null,null,null]);
});

test('a group that only had words can get controls', t => {
    const {Node}=dom(t);
    const tree=new Node(), sync=accessibility(tree,()=>0);
    const bar=item(1,{role:'Toolbar',label:'Session',value:'Stopped',interactive:false});
    sync([bar]);
    // A browser keeps the words as a node that is no element.
    const words=new Node();
    delete words.dataset;
    sync.element(1).append(words);
    sync([bar,item(2,{in:1,label:'Pause'})]);
    assert.deepEqual(sync.element(1).childNodes,[sync.element(2)]);
});

test('a sentence with a link in it is read as words, link, words', t => {
    const {Node}=dom(t);
    const tree=new Node(), sync=accessibility(tree,()=>{});
    const nodes=label=>[item(1,{role:'StaticText',label,interactive:false}),item(2,{role:'Link',label:'the notes',in:1})];
    sync(nodes('See the notes, please.'));
    const [text]=tree.childNodes, read=()=>text.childNodes.map(n=>(n.getAttribute('role')??'')+n.textContent+(n.getAttribute('aria-label')??''));
    assert.deepEqual([text.getAttribute('role'),text.getAttribute('aria-label')],[null,null]);
    assert.deepEqual(read(),['See ','linkthe notes',', please.']);
    const link=text.childNodes[1];
    sync(nodes('Read the notes'));
    assert.deepEqual(read(),['Read ','linkthe notes']);
    assert.equal(text.childNodes[1],link,'a reader keeps its place');
});

// What `MarkdownView` publishes on a page that is scrolled a little: the button of a sample first, then
// links and check boxes, all in the view of the text.
const plan='Plan\n\nThere are the notes, and more here.\n\n- [x] Buy milk\n- [ ] Water the plants\n\nlet copy = 1;\n\nThe end.';
const planned=(more={})=>{
    const part=(id,role,label,rest)=>item(id,{role,label,in:1,view:[0,-20,300,400],...rest});
    return [item(1,{role:'Document',label:'Formatted text',value:plan,interactive:false,readonly:true,w:300,h:300,...more}),
        part(2,'Button','Copy',{y:150}),part(3,'Link','the notes',{y:-20,description:'https://example.com/a',off:true}),
        part(4,'Link','here',{y:-20,off:true}),part(5,'Checkbox','Buy milk',{y:30,checked:true}),
        part(6,'Checkbox','Water the plants',{y:60,checked:false})];
};

test('formatted text is read as its words, with links and check boxes in their places', t => {
    const {Node}=dom(t);
    const tree=new Node(), sync=accessibility(tree,()=>{});
    sync(planned());
    const [page]=tree.childNodes, [area]=page.childNodes;
    const read=()=>area.childNodes.filter(n=>!n.dataset.stays).map(n=>
        [n.getAttribute('role'),n.getAttribute('aria-label')??n.textContent.trim(),n.getAttribute('aria-checked')].filter(Boolean).join(' '));
    assert.deepEqual([page.getAttribute('role'),page.getAttribute('aria-label')],['document','Formatted text']);
    assert.deepEqual(read(),['Plan\n\nThere are','link the notes',', and more','link here','.','checkbox Buy milk true',
        'checkbox Water the plants false','let copy = 1;\n\nThe end.','button Copy']);
    assert.equal(sync.element(3).getAttribute('aria-description'),'https://example.com/a');
    // The words lie where the person is, or standing on them would scroll the page away.
    assert.equal(area.childNodes.find(n=>n.textContent.startsWith('Plan')).style.top,area.scrollTop+'px');
    const milk=sync.element(5);
    const [first,...rest]=planned();
    sync([first,...rest.map(n=>n.id===5?{...n,checked:false}:n)]);
    assert.equal(sync.element(5),milk);
    assert.ok(read().includes('checkbox Buy milk false'),'the state follows');
    sync([planned({value:'Only words now.'})[0]]);
    assert.equal(page.textContent,'Only words now.');
});

test('a card says the facts it shows, with a control in it too', t => {
    const {Node}=dom(t);
    const tree=new Node(), sync=accessibility(tree,()=>{});
    sync([item(1,{role:'Group',label:'Dining table, 75%',interactive:false}),item(2,{label:'Turn off',in:1}),
        item(3,{role:'Toolbar',label:'Session',interactive:false}),item(4,{label:'Pause',in:3})]);
    assert.deepEqual(shape(tree),[['Dining table, 75%','button Turn off']].map(inside=>['',inside]).concat([['toolbar Session',['button Pause']]]));
});

test('reading on past the edge of a list scrolls the application', t => {
    const {Node}=dom(t), sent=[];
    const tree=new Node(), sync=accessibility(tree,(...event)=>sent.push(event));
    const view=[0,100,300,200], row=(id,y,off)=>item(id,{y,h:50,w:300,view,off});
    sync([item(1),row(2,50,true),row(3,100),row(4,350,true)]);
    const area=tree.childNodes[1];
    assert.deepEqual(area.childNodes.filter(n=>!n.dataset.stays).map(n=>n.style.top),['0px','50px','300px']);
    assert.equal(area.scrollTop,50,'what lies above can be scrolled to as well');
    area.handlers.scroll();
    assert.deepEqual(sent,[]);
    area.scrollTop=150;
    area.handlers.scroll();
    assert.deepEqual(sent,[[5,150,200,0,0],[4,150,200,0,100],[6,150,200,0,0]]);
    assert.equal(area.scrollTop,50);
});

test('news is said once, and what stands there from the start is not', t => {
    const {Node}=dom(t), heard=[];
    const tree=new Node(), sync=accessibility(tree,()=>{},undefined,(...news)=>heard.push(news));
    const status=(id,label,more)=>item(id,{role:'Status',label,news:label,live:'polite',...more});
    sync([status(1,'Ready')]);
    sync([status(1,'Ready'),status(2,'Message archived')]);
    sync([status(1,'Ready',{x:4}),status(2,'Message archived')]);
    assert.deepEqual(heard.splice(0),[['Message archived','polite']]);
    sync([status(1,'Ready'),status(4,'Sent'),status(5,'Saved')]);
    assert.deepEqual(heard.splice(0),[['Sent. Saved','polite']]);
    sync([status(1,'Total',{news:'12',live:'assertive'}),item(3)]);
    assert.deepEqual(heard,[['12','assertive']]);
    assert.equal(tree.childNodes[0].getAttribute('aria-live'),'off');
});

test('what a program prints is said once, and also when snapshots were left out', t => {
    const {Node}=dom(t), heard=[];
    const tree=new Node(), sync=accessibility(tree,()=>{},undefined,(...news)=>heard.push(news));
    const shell=(printed,news)=>sync([item(1,{role:'Terminal',printed,news})]);
    shell(3,'a\nb\n$');
    assert.deepEqual(heard,[]);
    shell(5,'a\nb\n$\nhi\n$');
    shell(5,'a\nb\n$\nhi\n$');
    // The same words again are news as well.
    shell(9,'hi\n$\nhi\n$\nhi\n$');
    assert.deepEqual(heard,[['hi\n$','polite'],['hi\n$\nhi\n$','polite']]);
});

test('the page has a place for news before there is any', async t => {
    const {surface}=await fixture(t);
    const places=surface.childNodes.filter(n=>n.getAttribute('aria-live'));
    assert.deepEqual(places.map(n=>n.getAttribute('aria-live')),['polite','assertive']);
    assert.ok(places.every(n=>!n.childNodes.length));
});

test('the field somebody writes in goes by its own name', async t => {
    const nodes=[item(1,{role:'Group',label:'Page',interactive:false,focused:true}),
        item(2,{role:'TextBox',label:'City',focused:true,in:1})];
    const snapshot=new TextEncoder().encode(JSON.stringify(nodes));
    const f=await fixture(t,()=>0,{},undefined,{
        rg_frame:()=>2|8,rg_data:()=>16,rg_size:()=>4,rg_access_revision:()=>0,rg_editor_kind:()=>0,rg_caret:()=>0,
        rg_access:()=>1<<20,rg_access_size:()=>snapshot.length
    },snapshot);
    assert.equal(f.editor.getAttribute('aria-label'),'City');
});

test('a new line in a field that a screen reader reads stands there before the next key', async t => {
    const words=new TextEncoder().encode('Hello\n');
    const snapshot=new TextEncoder().encode(JSON.stringify([item(1,{role:'TextBox',label:'City',focused:true})]));
    let typed=false;
    const f=await fixture(t,kind=>{typed||=kind===7;return 0;},{},undefined,{
        rg_frame:()=>2|8,rg_data:()=>16,rg_size:()=>4,rg_access_revision:()=>0,rg_editor_kind:()=>0,rg_caret:()=>0,
        rg_access:()=>1<<20,rg_access_size:()=>snapshot.length,
        rg_document:()=>1<<19,rg_document_size:()=>words.length-!typed,rg_selection:()=>-1
    },snapshot);
    new Uint8Array(f.memory.buffer,1<<19,words.length).set(words);
    const el=f.tree.childNodes[0];
    el.after=()=>{};
    el.handlers.click({isTrusted:true,target:el});
    assert.equal(f.editor.value,'Hello');
    f.editor.handlers.beforeinput({isTrusted:true,inputType:'insertParagraph',cancelable:true,preventDefault(){}});
    assert.equal(f.editor.value,'Hello\n');
});

test('dictation that corrects a word leaves the caret behind all of it, and a wheel over the elements scrolls', async t => {
    const words=new TextEncoder().encode('add too tests');
    const snapshot=new TextEncoder().encode(JSON.stringify([item(1,{role:'TextBox',label:'City',focused:true})]));
    const sent=[];
    const f=await fixture(t,(kind,x,y)=>{sent.push([kind,x,y]);return 0;},{},undefined,{
        rg_frame:()=>2|8,rg_data:()=>16,rg_size:()=>4,rg_access_revision:()=>0,rg_editor_kind:()=>0,rg_caret:()=>0,
        rg_access:()=>1<<20,rg_access_size:()=>snapshot.length,
        rg_document:()=>1<<19,rg_document_size:()=>words.length,rg_selection:()=>-1
    },snapshot);
    new Uint8Array(f.memory.buffer,1<<19,words.length).set(words);
    const el=f.tree.childNodes[0];
    el.after=()=>{};
    el.handlers.click({isTrusted:true,target:el});
    Object.assign(f.editor,{value:'add two tests',selectionStart:13,selectionEnd:13});
    sent.length=0;
    f.editor.handlers.input({isTrusted:true});
    assert.deepEqual(sent.map(([kind,x,y])=>kind===34?[kind,x,y]:[kind]),[[34,5,6],[9],[34,13,13]]);
    sent.length=0;
    f.tree.handlers.wheel({isTrusted:true,clientX:5,clientY:5,deltaX:0,deltaY:30,preventDefault(){}});
    assert.ok(sent.some(([kind])=>kind===4));
});

test('an application that was scrolled away stands still, and shows once what is new', async t => {
    let look, flags=2|4, ticks=0;
    globalThis.IntersectionObserver=class{constructor(f){look=yes=>f([{isIntersecting:yes}]);}observe(){}disconnect(){}};
    t.after(()=>{delete globalThis.IntersectionObserver;});
    const waiting=[];
    const f=await fixture(t,kind=>{ticks+=kind===0;return flags;},{},undefined,{
        rg_frame:()=>flags,rg_data:()=>16,rg_size:()=>4,rg_access_revision:()=>-1,rg_resize:()=>flags,
    });
    // The fake page answered the first request with nothing.
    for(const hidden of [true,false]){document.hidden=hidden;document.handlers.visibilitychange();}
    globalThis.requestAnimationFrame=work=>waiting.push(work);
    const beat=()=>waiting.splice(0).forEach(work=>work(0));
    for(const hidden of [true,false]){document.hidden=hidden;document.handlers.visibilitychange();}
    beat();beat();
    assert.ok(ticks>=2&&waiting.length===1);
    look(false);
    // The frame that was asked for before is the last one.
    flags=4;
    beat();
    ticks=0;
    assert.equal(waiting.length,0);
    // Something arrives for it.
    flags=2;
    f.press('a');
    assert.equal(waiting.length,1);
    flags=4;
    beat();
    assert.equal(waiting.length,0);
    look(true);
    assert.equal(waiting.length,1);
    f.app.destroy();
});

test('a page where something only waits sleeps as long as it may', async t => {
    const waits=[], ticks=[];
    let flags=4|32;
    const f=await fixture(t,()=>flags,{},undefined,{
        rg_event:(kind,x,y,dt)=>{if(kind===0)ticks.push(dt);return flags;},rg_frame:()=>flags,rg_data:()=>16,rg_size:()=>4,rg_access_revision:()=>-1,rg_rest_ms:()=>900,
    });
    const later=globalThis.setTimeout, now=globalThis.requestAnimationFrame;
    t.after(()=>{globalThis.setTimeout=later;globalThis.requestAnimationFrame=now;});
    let ring, frame, time=1;
    globalThis.setTimeout=(work,ms)=>{waits.push(ms);ring=()=>{time+=ms;work();frame(time+=16);};return 1;};
    globalThis.requestAnimationFrame=work=>{frame=work;return 1;};
    for(const hidden of [true,false]){document.hidden=hidden;document.handlers.visibilitychange();}
    ring();ring();
    assert.deepEqual(waits,[900,900,900]);
    assert.equal(ticks.at(-1),916,'the time that went by is told');
    f.app.destroy();
});

test('a hidden page rests, and is painted whole when somebody looks again', async t => {
    const asked=[];
    let frames=0;
    const f=await fixture(t,()=>6,{},undefined,{
        // Something moves all the time.
        rg_frame:()=>{frames++;return 2|4;},rg_data:()=>16,rg_size:()=>4,rg_access_revision:()=>-1,
        rg_patches:on=>{asked.push(on);},rg_areas_size:()=>0,rg_areas:()=>0,
    });
    const waiting=new Map();
    let number=0;
    globalThis.requestAnimationFrame=work=>{waiting.set(++number,work);return number;};
    globalThis.cancelAnimationFrame=n=>waiting.delete(n);
    const beat=()=>{const all=[...waiting.values()];waiting.clear();all.forEach(work=>work(0));};
    f.imports.env.rg_wake_after(0);
    for(const hidden of [true,false]){document.hidden=hidden;document.handlers.visibilitychange();}
    beat();beat();
    assert.ok(waiting.size===1&&frames>2);
    document.hidden=true;
    document.handlers.visibilitychange();
    assert.equal(waiting.size,0);
    // A timer of the application may still ring. It does not make the page draw.
    const before=frames;
    await new Promise(done=>setTimeout(done,5));
    beat();
    assert.deepEqual([waiting.size,frames],[0,before]);
    asked.length=0;
    document.hidden=false;
    document.handlers.visibilitychange();
    assert.deepEqual(asked,[1]);
    assert.ok(frames>before&&waiting.size===1);
    // The same after the system took the canvas away.
    f.canvas.handlers.contextrestored();
    assert.deepEqual(asked,[1,1]);
    f.app.destroy();
});

test('trustedInput also covers synthetic events on mirrored nodes', async t => {
    const snapshot=new TextEncoder().encode(JSON.stringify([item(1)]));
    const f=await fixture(t,()=>0,{trustedInput:true},undefined,{
        rg_frame:()=>2,rg_data:()=>16,rg_size:()=>4,rg_access_revision:()=>0,
        rg_access:()=>1<<20,rg_access_size:()=>snapshot.length
    },snapshot);
    const el=f.tree.childNodes[0];
    f.events.length=0;
    el.handlers.click({isTrusted:false,target:el});
    el.handlers.focus({isTrusted:false,target:el});
    el.handlers.keydown({isTrusted:false,target:el,key:'Enter'});
    assert.deepEqual(f.events,[]);
    el.handlers.click({isTrusted:true,target:el});
    assert.deepEqual(kinds(f.events),[16]);
});

test('an image over the cache budget is uploaded once', t => {
    let uploads=0;
    const {Node}=dom(t);
    const element=globalThis.document.createElement;
    document.createElement=()=>Object.assign(element(),{getContext:()=>({putImageData(){uploads++;}})});
    const previous=globalThis.ImageData;
    globalThis.ImageData=class {};
    t.after(()=>{globalThis.ImageData=previous;});
    const w=2049,h=2048;
    const buffer=new ArrayBuffer(4+96);
    const view=new DataView(buffer);
    for(const [word,value] of [[0,6],[1,96],[22,w],[23,h]])view.setUint32(4+word*4,value,true);
    view.setFloat32(4+21*4,7,true);
    const nothing=()=>{};
    const ctx=new Proxy({canvas:new Node()},{get:(target,name)=>name in target?target[name]:nothing,set:()=>true});
    const memory=new ArrayBuffer(w*h*4+104);
    new Uint8Array(memory).set(new Uint8Array(buffer));
    const paint=renderer(ctx,()=>'');
    const api={rg_texture:()=>104,rg_texture_size:()=>w*h*4};
    paint(memory,0,100,1,api);
    paint(memory,0,100,1,api);
    assert.equal(uploads,1);
});

test('a failed module load is not cached, so the docs gallery can retry', async t => {
    const {Node}=dom(t);
    const stage=new Node();
    stage.dataset.gallery='controls:base';
    stage.querySelector=()=>new Node();
    Object.assign(document,{documentElement:{dataset:{}},querySelectorAll:()=>[],
        querySelector:()=>stage});
    const replaced=(name,value)=>{
        const old=Object.getOwnPropertyDescriptor(globalThis,name);
        Object.defineProperty(globalThis,name,{value,configurable:true,writable:true});
        t.after(()=>old ? Object.defineProperty(globalThis,name,old) : delete globalThis[name]);
    };
    replaced('location',{search:''});
    const requests=[];
    replaced('fetch',async url=>{
        requests.push(url.pathname);
        return {ok:false,status:503};
    });
    await import('../web/docs/demo.js');
    await new Promise(resolve=>setImmediate(resolve));
    const [notice]=stage.firstChild.childNodes;
    const retry=notice.childNodes[1];
    assert.equal(retry.hidden,false);
    assert.equal(retry.textContent,'Retry');
    retry.onclick();
    await new Promise(resolve=>setImmediate(resolve));
    assert.deepEqual(requests.map(path=>path.split('/').pop()),['gallery-base.wasm','gallery-base.wasm']);
});

const MONO='ui-monospace, SFMono-Regular, Menlo, Consolas, "Liberation Mono", monospace';
const FACES=[
    [400,'400 13px system-ui, sans-serif'],
    [700,'700 13px system-ui, sans-serif'],
    [400+1024,'400 13px '+MONO],
    [600+2048,'italic 600 13px system-ui, sans-serif'],
    [700+1024+2048,'italic 700 13px '+MONO],
];

test('an encoded weight chooses the family and slant', () => {
    for(const [face,css] of FACES)assert.equal(font(13,face),css);
});

test('text is measured in the same font it is drawn with', async t => {
    const f=await fixture(t);
    new Uint8Array(f.memory.buffer,64,1).set([97]);
    for(const [face,css] of FACES)
        assert.equal(f.imports.env.rg_measure(64,1,13,face),css.length);
    const drawn=[];
    const ctx=new Proxy({canvas:{width:100,height:100},fillText(){drawn.push(this.font);}},
        {get:(target,name)=>name in target?target[name]:()=>{}});
    const buffer=new ArrayBuffer(4+FACES.length*96);
    const view=new DataView(buffer);
    FACES.forEach(([face],n)=>{
        const at=4+n*96;
        view.setUint32(at,3,true);view.setUint32(at+4,96,true);
        view.setFloat32(at+16*4,13,true);view.setFloat32(at+17*4,face,true);
    });
    renderer(ctx,()=>'')(buffer,0,buffer.byteLength,1,{});
    assert.deepEqual(drawn,FACES.map(([,css])=>css));
});

test('a text is ordered by its own direction, whatever the page around it is', () => {
    const drawn=[];
    const ctx=new Proxy({canvas:{width:100,height:100},direction:'rtl',textAlign:'start',
        fillText(text,x){drawn.push([this.direction,this.textAlign,x]);}},
        {get:(target,name)=>name in target?target[name]:()=>{}});
    const buffer=new ArrayBuffer(4+3*96), view=new DataView(buffer);
    [0,1,0].forEach((fromRight,n)=>{
        const at=4+n*96;
        view.setUint32(at,3,true);view.setUint32(at+4,96,true);
        view.setFloat32(at+6*4,10*n,true);view.setUint32(at+23*4,fromRight,true);
    });
    renderer(ctx,()=>'')(buffer,0,buffer.byteLength,1,{});
    assert.deepEqual(drawn,[['ltr','left',0],['rtl','left',10],['ltr','left',20]]);
});

// One area with three corners, as the runtime packs it.
function area(count=3,length=96+24) {
    const buffer=new ArrayBuffer(4+length), view=new DataView(buffer);
    for(const [word,value] of [[0,7],[1,length],[14,0xff112233],[22,count]])view.setUint32(4+word*4,value,true);
    [[4,100],[5,100],[24,1],[25,2],[26,30],[27,4],[28,5],[29,60]]
        .forEach(([word,value])=>view.setFloat32(4+word*4,value,true));
    return buffer;
}

test('an area is one filled path through its corners', () => {
    const calls=[];
    const ctx=new Proxy({canvas:{width:100,height:100}},{get:(target,name)=>name in target?target[name]
        :(...args)=>{if(/^(moveTo|lineTo|closePath|fill)$/.test(name))calls.push([name,...args,name==='fill'?target.fillStyle:'']);}});
    const paint=renderer(ctx,()=>'');
    const buffer=area();
    paint(buffer,0,buffer.byteLength,1,{});
    assert.deepEqual(calls,[['moveTo',1,2,''],['lineTo',30,4,''],['lineTo',5,60,''],['closePath',''],['fill','#112233ff']]);
    // More corners than it brings, or too few.
    for(const count of [2,4,1<<30]) {
        const bad=area(count);
        assert.throws(()=>paint(bad,0,bad.byteLength,1,{}),/Invalid area/);
    }
});

test('a painting is painted in parts, looked at and shown pixel on pixel', async t => {
    const f=await fixture(t), made=[];
    let honest=true;
    document.createElement=()=>{
        const calls=[], canvas={width:0,height:0,calls,getContext:()=>context};
        const context=new Proxy({canvas,
            getImageData(x,y,w,h) {
                calls.push('read '+w+'x'+h);
                const data=new Uint8ClampedArray(w*h*4).fill(7);
                // Lines of black and white are half of the light, and the grey a fifth.
                if(honest)for(let i=0;i<w;i++)data.fill(i<w/2?127:56,((h-1)*w+i)*4,((h-1)*w+i)*4+4);
                return {data};
            }},{get:(target,name)=>name in target?target[name]:(...a)=>{calls.push([name,...a]);}});
        made.push(canvas);
        return canvas;
    };
    const {env}=f.imports, stream=area();
    new Uint8Array(f.memory.buffer,64,stream.byteLength).set(new Uint8Array(stream));
    env.rg_painting_paint(9,20,16,2,1,64,stream.byteLength);
    const canvas=made[0], fills=()=>canvas.calls.filter(c=>c[0]==='fillRect').length;
    assert.deepEqual([canvas.width,canvas.height,fills()],[20,16,1]);
    assert.equal(canvas.calls.at(-1),'read 1x1','the browser finishes each part');
    env.rg_painting_paint(9,20,16,2,0,64,stream.byteLength);
    assert.equal(fills(),1,'a second part keeps the first');
    const seen=()=>new Uint8Array(f.memory.buffer,4096,3*3*4+4);
    seen().fill(0);
    assert.equal(env.rg_painting_light(9,7.3,3,3,4096),1);
    assert.ok(seen().subarray(0,36).every(v=>v===7));
    assert.ok(seen().subarray(36).every(v=>v===0),'the lines with a known light stay outside');
    seen().fill(0);
    honest=false;
    assert.equal(env.rg_painting_light(9,7.3,3,3,4096),0,'the browser gives wrong pixels');
    assert.ok(seen().every(v=>v===0));
    assert.equal(env.rg_painting_light(8,7.3,3,3,4096),0);
    // On the screen it lands on whole pixels.
    const drawn=[], ctx=new Proxy({canvas:{width:9,height:9}},
        {get:(o,name)=>name in o?o[name]:(...a)=>{if(name==='drawImage')drawn.push(a);}});
    const scene=area(), view=new DataView(scene), known={get:id=>id===9?canvas:undefined};
    view.setUint32(4,8,true);
    view.setFloat32(4+16*4,1.3,true);view.setFloat32(4+17*4,2.1,true);view.setUint32(4+22*4,9,true);
    renderer(ctx,()=>'',known)(scene,0,scene.byteLength,2,{});
    assert.deepEqual(drawn,[[canvas,3,4]]);
    env.rg_painting_drop(9);
    assert.equal(canvas.width,0,'its memory is given back');
    assert.equal(env.rg_painting_light(9,7.3,3,3,4096),0);
});

test('a dropped file reaches the application and never replaces the page', async t => {
    let taken=1;
    const f=await fixture(t,kind=>kind===31?taken:0);
    const drag=(name,more={})=>{
        const e={isTrusted:true,clientX:5,clientY:6,prevented:false,preventDefault(){this.prevented=true;},
            dataTransfer:{types:['Files'],files:[new File(['abc'],'a.txt')],getData:()=>''},...more};
        f.surface.handlers[name](e);
        return [e.prevented,e.dataTransfer.dropEffect];
    };
    assert.deepEqual(drag('dragenter'),[true,'copy']);
    taken=0;
    assert.deepEqual(drag('dragover'),[true,'none']);
    assert.equal(drag('drop')[0],true);
    assert.deepEqual(kinds(f.events),[31,31,31]);
    const sent=new TextDecoder().decode(new Uint8Array(f.memory.buffer,8,100)).split('\0')[0];
    assert.deepEqual(JSON.parse(sent),{files:[{file:1,name:'a.txt',size:3,type:''}],text:''});
    // It can be read in parts from then on.
    new Uint8Array(f.memory.buffer,8,100).fill(0);
    f.imports.env.rg_request(9,2,1,1,2,0,0);
    await new Promise(done=>setTimeout(done,5));
    assert.deepEqual(f.events.map(e=>[e.kind,e.length]),[[30,2]]);
    assert.deepEqual([...new Uint8Array(f.memory.buffer,8,2)],[98,99]);
});

// What a phone does with the page: fingers reach Rust, which says when a menu is wanted.
async function phone(t,options={},extra={}){
    const touched=[], info=[0,100,300,40,20,0,0];
    const f=await fixture(t,kind=>f?.reply?.(kind)??1,options,'Linux armv8l',{
        rg_touch_feel(){},rg_touch(...args){touched.push(args.slice(0,4));return 0;},
        rg_touch_info:n=>info[n],rg_frame:()=>2,rg_data:()=>16,rg_size:()=>4,rg_access_revision:()=>-1,
        rg_editor_kind:()=>0,...extra
    },extra.snapshot);
    f.canvas.getContext=()=>({getImageData:()=>({data:[0,0,0,255]})});
    const finger=(type,x,y,more={})=>f.canvas.handlers[type]({type,isTrusted:true,pointerType:'touch',
        pointerId:4,clientX:x,clientY:y,timeStamp:10,preventDefault(){},...more});
    const menu=()=>f.surface.childNodes.find(n=>n.attributes.role==='toolbar');
    return Object.assign(f,{touched,info,finger,menu});
}

test('a pen says how hard it presses before it draws, and a finger says nothing', async t => {
    const pressed=[], f=await phone(t,{},{rg_pen(v){pressed.push([v,f.touched.length]);}});
    f.finger('pointerdown',20,30,{pointerType:'pen',pressure:.25});
    f.finger('pointermove',20,60,{pointerType:'pen',pressure:.75});
    f.finger('pointerup',20,60,{pointerType:'pen',pressure:0});
    assert.deepEqual(pressed.map(p=>p[0]),[.25,.75,0]);
    assert.equal(pressed[0][1],0,'it is known before the press');
    f.finger('pointerdown',20,30,{pointerId:5,pressure:.5});
    assert.equal(pressed.at(-1)[0],-1);
});
test('a finger in a phone browser selects text and its menu copies it', async t => {
    const f=await phone(t);
    f.finger('pointerdown',20,30);
    f.finger('pointermove',20,60);
    assert.deepEqual(f.touched,[[5,0,20,30],[5,1,20,60]]);
    assert.equal(f.menu(),undefined);
    f.info[0]=1|8;
    f.finger('pointerup',20,60);
    assert.deepEqual(f.menu().childNodes.map(n=>n.textContent),['Copy','Select all']);
    f.setClip('a word');
    f.events.length=0;
    f.menu().childNodes[0].handlers.click();
    assert.deepEqual(kinds(f.events),[24]);
    assert.deepEqual(f.written,['a word']);
    assert.deepEqual(f.touched.at(-1),[0,4,0,0],'the menu is closed');
});

test('a page around does not scroll with a finger that a control holds', async t => {
    const f=await phone(t);
    const asked=kind=>{
        let kept=false;
        f.surface.handlers[kind]({type:kind,isTrusted:true,cancelable:true,preventDefault(){kept=true;}});
        return kept;
    };
    f.info[0]=64;
    assert.equal(asked('touchstart'),false,'no finger is down');
    f.finger('pointerdown',20,30);
    assert.equal(asked('touchstart'),true);
    f.info[0]=0;
    assert.equal(asked('touchmove'),false,'the page scrolls');
    f.info[0]=64;
    assert.equal(asked('touchmove'),true,'something was picked up after a rest');
});

test('a page can bring its own clipboard for a browser that refuses', async t => {
    let words='from the page';
    const taken=[];
    const f=await phone(t,{readClipboard:async()=>words,writeClipboard:async s=>{taken.push(s);}});
    f.info[0]=1|4;
    const paste=async()=>{
        f.finger('pointerdown',20,30);f.finger('pointerup',20,30);
        const key=f.menu().childNodes[0];
        assert.equal(key.textContent,'Paste');
        f.events.length=0;key.handlers.click();
        await new Promise(done=>setTimeout(done,0));
        return f.events.filter(e=>e.kind===23).map(e=>e.text);
    };
    assert.deepEqual(await paste(),['from the page']);
    words=null;
    assert.deepEqual(await paste(),[],'the person gave nothing');
    f.info[0]=1|8;f.finger('pointerdown',20,30);f.finger('pointerup',20,30);
    f.setClip('a word');
    f.menu().childNodes[0].handlers.click();
    assert.deepEqual([taken,f.written],[['a word'],[]]);
});

test('Cut in the menu takes the words away once the browser has them', async t => {
    for(const [refused,sent] of [[false,[24,24,25]],[true,[24]]]){
        const f=await phone(t,{writeClipboard:async()=>{if(refused)throw new Error('not allowed');}});
        t.mock.method(console,'warn',()=>{});
        f.reply=()=>1;
        f.info[0]=1|4|8;f.finger('pointerdown',20,30);f.finger('pointerup',20,30);
        f.setClip('a word');
        f.events.length=0;
        const key=f.menu().childNodes[0];
        assert.equal(key.textContent,'Cut');
        key.handlers.click();
        await new Promise(done=>setTimeout(done,0));
        assert.deepEqual(kinds(f.events),sent,refused?'they stay when it refuses':'');
    }
});

async function over(t,node,state){
    const snapshot=new TextEncoder().encode(JSON.stringify([{id:1,label:'It',x:0,y:0,w:400,h:600,...node}]));
    const f=await phone(t,{readClipboard:async()=>''},{snapshot,rg_access_revision:()=>0,
        rg_access:()=>1<<20,rg_access_size:()=>snapshot.length});
    f.info[0]=state;
    f.finger('pointerdown',20,30);f.finger('pointerup',20,30);
    return f.menu().childNodes.map(n=>n.textContent);
}

test('a finger that explores finds the elements, and an ordinary one the picture', async t => {
    const snapshot=new TextEncoder().encode(JSON.stringify([item(1)]));
    const f=await phone(t,{},{snapshot,rg_access_revision:()=>0,rg_access:()=>1<<20,rg_access_size:()=>snapshot.length});
    f.canvas.setPointerCapture=()=>{};
    assert.ok(!f.tree.style.pointerEvents,'a mouse works on the picture');
    f.media.matches=true;f.media.handlers.change();
    assert.equal(f.tree.style.pointerEvents,'auto');
    const el=f.tree.childNodes[0];
    el.getBoundingClientRect=()=>({left:0,top:0,right:80,bottom:40});
    const touch=(x,y,timeStamp)=>f.tree.handlers.pointerdown({type:'pointerdown',isTrusted:true,target:el,
        pointerType:'touch',pointerId:4,clientX:x,clientY:y,timeStamp,preventDefault(){}});
    // VoiceOver acts with a touch in the very middle.
    touch(40,20,1000);
    assert.equal(f.tree.style.pointerEvents,'auto','the next one is found as well');
    f.touched.length=0;f.events.length=0;
    touch(12,9,3000);
    assert.deepEqual(f.touched,[[5,0,12,9]],'the picture gets what met an element');
    el.handlers.click({type:'click',isTrusted:true,target:el,timeStamp:3100});
    assert.deepEqual(kinds(f.events),[],'one tap is one press');
    el.handlers.click({type:'click',isTrusted:true,target:el,timeStamp:9000});
    assert.deepEqual(kinds(f.events),[16]);
});

test('letting go after a long hold is no second press', async t => {
    const snapshot=new TextEncoder().encode(JSON.stringify([item(1)]));
    const f=await phone(t,{},{snapshot,rg_access_revision:()=>0,rg_access:()=>1<<20,rg_access_size:()=>snapshot.length});
    f.canvas.setPointerCapture=()=>{};
    f.media.matches=true;f.media.handlers.change();
    const el=f.tree.childNodes[0];
    el.getBoundingClientRect=()=>({left:0,top:0,right:80,bottom:40});
    const touch=(type,on,timeStamp)=>on.handlers[type]({type,isTrusted:true,target:el,
        pointerType:'touch',pointerId:4,clientX:12,clientY:9,timeStamp,preventDefault(){}});
    touch('pointerdown',f.tree,1000);
    // The finger rested for more than a second. Then the browser says that it clicked.
    for(const [on,at] of [[f.tree,2400],[f.canvas,5400]]){
        if(on===f.canvas)touch('pointerdown',f.canvas,4000);
        touch('pointerup',on,at);
        f.events.length=0;
        el.handlers.click({type:'click',isTrusted:true,target:el,timeStamp:at+2});
        assert.deepEqual(kinds(f.events),[]);
    }
    el.handlers.click({type:'click',isTrusted:true,target:el,timeStamp:9000});
    assert.deepEqual(kinds(f.events),[16],'a screen reader still presses');
});

test('the elements are out of the way from the first ordinary touch on', async t => {
    const f=await phone(t);
    f.canvas.setPointerCapture=()=>{};
    f.media.matches=true;f.media.handlers.change();
    const target={getBoundingClientRect:()=>({left:0,top:0,right:80,bottom:40})};
    f.tree.handlers.pointerdown({type:'pointerdown',isTrusted:true,target,pointerType:'touch',pointerId:4,
        clientX:12,clientY:9,timeStamp:1000,preventDefault(){}});
    // Safari ends a short tap on the element, though the picture asked for the finger.
    f.tree.handlers.pointerup({type:'pointerup',isTrusted:true,target,pointerType:'touch',pointerId:4,
        clientX:12,clientY:9,timeStamp:1060,preventDefault(){}});
    assert.deepEqual(f.touched,[[5,0,12,9],[5,2,12,9]]);
    assert.equal(f.tree.style.pointerEvents,'');
});

test('the menu over a terminal never sends the shell a shortcut', async t => {
    assert.deepEqual(await over(t,{role:'Terminal'},1|4|8),['Copy','Paste']);
});

test('a right click on text offers what can be done with it', async t => {
    const offer=async(node,clip)=>{
        const snapshot=new TextEncoder().encode(JSON.stringify([{id:1,label:'It',x:0,y:0,w:400,h:600,...node}]));
        const f=await phone(t,{readClipboard:async()=>'from elsewhere'},{snapshot,rg_access_revision:()=>0,
            rg_access:()=>1<<20,rg_access_size:()=>snapshot.length});
        // The application takes the keys and has no menu of its own.
        f.reply=kind=>+(kind!==18);
        f.setClip(clip);
        let kept=false;
        f.canvas.handlers.contextmenu({type:'contextmenu',isTrusted:true,clientX:20,clientY:30,preventDefault(){kept=true;}});
        const menu=f.surface.childNodes.find(n=>n.attributes.role==='menu');
        assert.equal(kept,!!menu,'the menu of the browser stays away only for ours');
        return {f,menu,names:menu?.childNodes.map(n=>n.textContent)};
    };
    const field={role:'TextBox',value:'words'};
    const {f,menu,names}=await offer(field,'words');
    assert.deepEqual(names,['Cut','Copy','Paste','Select all']);
    f.events.length=0;
    menu.childNodes[1].handlers.click();
    assert.deepEqual(f.written,['words']);
    assert.ok(!f.surface.childNodes.includes(menu),'it closes');
    assert.deepEqual((await offer(field,'')).names,['Paste','Select all']);
    assert.deepEqual((await offer({role:'Document'},'a sentence')).names,['Copy']);
    assert.deepEqual((await offer({role:'Terminal'},'ls')).names,['Copy','Paste']);
    assert.equal((await offer({role:'Document'},'')).menu,undefined);
});

test('an empty field has nothing to select', async t => {
    assert.deepEqual(await over(t,{role:'TextBox',value:''},1|4),['Paste']);
    assert.deepEqual(await over(t,{role:'MultilineTextBox',value:'words'},1|4),['Paste','Select all']);
});

test('a pen scrolls a phone and selects beside a mouse', async t => {
    const f=await phone(t);
    f.media.matches=true;
    const pen={pointerType:'pen',isPrimary:true}, held=[];
    Object.assign(f.canvas,{hasPointerCapture:()=>false,setPointerCapture:id=>held.push(id)});
    f.finger('pointerdown',20,30,pen);f.finger('pointermove',20,60,pen);f.finger('pointerup',20,60,pen);
    assert.deepEqual(f.touched.map(e=>e[1]),[0,1,2]);
    assert.deepEqual(held,[4]);
    f.touched.length=0;f.events.length=0;
    f.finger('pointermove',20,70,pen);
    assert.deepEqual(kinds(f.events),[1],'it hovers');
    f.media.matches=false;
    f.finger('pointerdown',20,30,pen);
    assert.deepEqual(f.touched,[]);
});

test('the back button of a phone closes what is open and then leaves the page', async t => {
    const f=await phone(t,{back:true});
    const past=[];
    Object.defineProperty(globalThis,'history',{configurable:true,value:{
        pushState(){past.push(1);},back(){past.pop();window.handlers.popstate({});}}});
    t.after(()=>delete globalThis.history);
    const tap=()=>{f.finger('pointerdown',1,1);f.finger('pointerup',1,1);};
    f.info[0]=32;tap();
    assert.equal(past.length,1);
    f.events.length=0;f.info[0]=0;
    past.pop();window.handlers.popstate({isTrusted:true});
    assert.deepEqual(kinds(f.events),[35]);
    // Closed in the app itself: nothing is left that a press on back would have to pass.
    f.info[0]=32;tap();f.info[0]=0;tap();
    assert.equal(past.length,0);
    assert.deepEqual(kinds(f.events),[]);
});

test('larger text of a phone enlarges the screen and stays with the keyboard open', async t => {
    const sizes=[];
    globalThis.getComputedStyle=()=>({});
    t.after(()=>delete globalThis.getComputedStyle);
    const f=await fixture(t,()=>0,{},'iPhone',{rg_resize:(...size)=>{sizes.push(size.slice(0,2));return 0;}});
    const size=(width,height,letter)=>{
        f.surface.clientWidth=width;f.surface.clientHeight=height;
        f.surface.childNodes[4].getBoundingClientRect=()=>({left:0,top:0,width:letter});
        f.media.matches=true;f.media.handlers.change();
        return sizes.at(-1);
    };
    assert.deepEqual(size(402,800,16),[402,800]);
    assert.deepEqual(size(402,800,20),[322,640]);
    assert.deepEqual(size(402,350,20),[322,280],'the keyboard came');
    assert.deepEqual(size(402,800,40),[320,637],'never narrower than the smallest phone');
    assert.deepEqual(size(800,340,20),[753,320],'turned on its side');
});

test('one press of Enter in a field reaches the application once', async t => {
    // The application does not say that it handled the key, so the browser goes on with it.
    const f=await fixture(t);
    for(const key of ['Enter','Unidentified']) { // a keyboard, and the one of an Android phone
        for(let i=0;i<2;i++) {
            f.press(key,{target:f.editor});
            f.editor.handlers.beforeinput({inputType:'insertLineBreak',cancelable:true,preventDefault(){}});
            const enters=f.events.splice(0).filter(e=>e.kind===7&&e.text==='Enter');
            assert.equal(enters.length,1,key);
        }
    }
});

test('the frame around the application goes with a press of the mouse', async t => {
    const f=await fixture(t);
    f.press('Tab');
    assert.equal(f.canvas.style.outline,'');
    f.canvas.hasPointerCapture=()=>false;f.canvas.setPointerCapture=()=>{};
    f.canvas.handlers.pointerdown({type:'pointerdown',isTrusted:true,target:f.canvas,isPrimary:true,
        pointerId:1,pointerType:'mouse',button:0,clientX:20,clientY:30,timeStamp:1,preventDefault(){}});
    assert.equal(f.canvas.style.outline,'none');
    f.press('Tab');
    assert.equal(f.canvas.style.outline,'');
});

test('forced colors preserve the original inks in a companion picture', () => {
    const fills=[];
    const ctx=new Proxy({canvas:{width:100,height:100},fill(){fills.push(this.fillStyle);}},
        {get:(target,name)=>name in target?target[name]:()=>{}});
    const buffer=new ArrayBuffer(4+96+9*4+10*4),view=new DataView(buffer);
    for(const [word,v] of [[0,9],[1,buffer.byteLength-4],[24,0xff112233],[32,4],[33,0],[36,1],[39,1],[42,4]])
        view.setUint32(4+word*4,v,true);
    for(const [word,v] of [[4,100],[5,100],[8,100],[9,100],[10,1],[13,1],[20,1],[26,1],[29,1],[37,40],[41,40]])
        view.setFloat32(4+word*4,v,true);
    renderer(ctx,()=>'')(buffer,0,buffer.byteLength,1,{}, {paper:'white',ink:'black'});
    assert.deepEqual(fills,['#112233ff']);
});

test('a pinch on a touchpad zooms the view under it, and elsewhere the page', async t => {
    const sent=[];
    const f=await fixture(t,()=>1,{},undefined,{
        rg_view_at:x=>+(x>100),rg_event(kind,x,y,a){sent.push([kind,x,y,a]);return 1;}
    });
    const pinch=(clientX,deltaY)=>{
        let kept=true;
        f.canvas.handlers.wheel({isTrusted:true,ctrlKey:true,clientX,clientY:40,deltaX:0,deltaY,deltaMode:0,preventDefault(){kept=false;}});
        return kept;
    };
    sent.length=0;
    assert.equal(pinch(50,-10),true,'the browser zooms its page');
    assert.deepEqual(sent,[]);
    assert.equal(pinch(150,-10),false);
    assert.equal(pinch(150,10),false);
    // A wheel with Ctrl held jumps by a whole notch, which would throw the view away.
    assert.equal(pinch(150,-1200),false);
    assert.deepEqual(sent.map(([kind,x,y])=>[kind,x,y]),Array(3).fill([22,150,40]));
    const [near,far,notch]=sent.map(s=>s[3]);
    assert.ok(Math.abs((1+near)*(1+far)-1)<1e-9,'there and back');
    assert.ok(near>0&&notch<0.7);
    // Safari tells the size since the start.
    sent.length=0;
    const gesture=(kind,scale)=>f.canvas.handlers[kind]({isTrusted:true,clientX:150,clientY:40,scale,preventDefault(){}});
    gesture('gesturestart',1);gesture('gesturechange',1.5);gesture('gesturechange',3);
    assert.ok(Math.abs(sent.reduce((all,s)=>all*(1+s[3]),1)-3)<1e-9);
});
test('a phone hides the scroll bars before the first finger, and a computer keeps them', async t => {
    for(const phone of [true,false]){
        const told=[];
        await fixture(t,()=>1,{},phone?'Linux armv8l':undefined,{rg_touch:()=>0,rg_touch_feel(android){told.push(android);}},undefined,()=>{
            const all=globalThis.matchMedia;
            globalThis.matchMedia=query=>({...all(query),matches:phone&&query==='(pointer: coarse)',addEventListener(){}});
        });
        assert.deepEqual(told,phone?[1]:[]);
    }
});
