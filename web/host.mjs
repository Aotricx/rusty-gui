// Framework entry. A mount owns one isolated WASM instance, scene and event loop.
import { renderer, paintings, font, news } from './scene.mjs';
import { accessibility, field } from './access.mjs';
import { fileStore, fileRequests } from './files.mjs';
import { scenes3d } from './scene3d.mjs';
import { mediaStore } from './media.mjs';

// Option turns a letter of a shortcut into a sign on a Mac: Command+Option+T arrives as a dagger.
// The key itself is meant.
export function keyName(e){
    const plain=/^(?:Key([A-Z])|Digit(\d))$/.exec(e.code??'');
    return e.altKey&&e.metaKey&&plain&&!/^[a-z\d]$/i.test(e.key)?(plain[1]?.toLowerCase()??plain[2]):e.key;
}

let nextHelpId=0;
// Larger pastes cross into Rust in pieces and are refused above the Rust host's limit.
const CHUNK=1<<20, PASTE_LIMIT=16<<20;
export async function mount(root,url,{route='',dark=false,compact,onActivity,onError,onInputRejected,trustedInput=false,touchDrag=false,fit=false,files,back=false,readClipboard,writeClipboard,labels={}}={}) {
    const surface=document.createElement('div'), canvas=document.createElement('canvas');
    const editor=document.createElement('textarea'), tree=document.createElement('div');
    surface.className=fit?'rg-surface rg-fit':'rg-surface'; tree.className='rg-tree';editor.className='rg-editor';
    canvas.tabIndex=0; canvas.setAttribute('role','application');
    canvas.setAttribute('aria-label',root.getAttribute('aria-label')||'Application');
    editor.tabIndex=-1; editor.autocomplete='off';editor.spellcheck=false;
    // The editor is emptied after every character, so a soft keyboard would otherwise see a
    // new sentence each time and capitalise or rewrite commands and keys.
    editor.autocapitalize='off';
    editor.setAttribute('autocorrect','off');
    editor.setAttribute('writingsuggestions','false');
    editor.setAttribute('aria-label','Text input');
    const help=document.createElement('span'), unit=document.createElement('span');
    help.hidden=true;
    help.id='rg-help-'+(++nextHelpId);
    help.textContent='Use Tab and Shift+Tab to move between controls. To leave the application, press Escape twice and then Tab or Shift+Tab.';
    canvas.setAttribute('aria-describedby',help.id);
    unit.className='rg-unit';
    // Screen readers read what is added here. Both stand empty from the start, as they have to.
    const spoken=Object.fromEntries(['polite','assertive'].map(how=>{
        const el=document.createElement('div');
        el.setAttribute('aria-live',how);
        Object.assign(el.style,{position:'absolute',top:'0',left:'0',width:'1px',height:'1px',overflow:'hidden',
            clipPath:'inset(50%)',pointerEvents:'none'});
        return [how,el];
    }));
    function say(words,how){
        const line=document.createElement('div');
        line.textContent=words;
        // News that follow at once must not take the place of what is not read yet.
        const now=performance.now();
        for(const old of [...spoken[how].children])if(now-old.said>2000)old.remove();
        line.said=now;
        spoken[how].append(line);
    }
    surface.append(canvas,tree,editor,help,unit,spoken.polite,spoken.assertive);
    const mac=/Mac|iP(hone|ad|od)/.test(globalThis.navigator?.platform||'');
    const apple=mac&&globalThis.navigator.maxTouchPoints>0;
    const trusted=e=>!(trustedInput&&e?.isTrusted===false);
    const measure=document.createElement('canvas').getContext('2d');
    let letters;
    const encoder=new TextEncoder(), decoder=new TextDecoder();
    const decode=bytes=>decoder.decode(bytes);
    const pictures=paintings(decode);
    const ownFiles=!files;
    files??=fileStore();
    const answer=(number,ok,data)=>send(30,+ok,0,number,0,0,data);
    const requested=fileRequests(files,answer), media=mediaStore(files,()=>send(28));
    const scenes=scenes3d(again);
    let module=url;
    let api;
    const string=(ptr,n)=>decode(new Uint8Array(api.memory.buffer,ptr,n));
    let wake, due=Infinity;
    const imports={env:{
        rg_wake_after(delay){
            const deadline=performance.now()+delay;
            if(deadline>=due)return;
            due=deadline;
            clearTimeout(wake);
            wake=setTimeout(()=>{ due=Infinity;send(28); },Math.min(delay,2147483647));
        },
        rg_measure(ptr,len,size,face) {
            measure.font=font(size,face);
            return measure.measureText(string(ptr,len)).width;
        },
        rg_letter(letter,face,em,left,above,width,height,out) {
            const text=String.fromCodePoint(letter);
            if(!out){measure.font=font(em,face);return measure.measureText(text).width;}
            const paper=letters??=document.createElement('canvas').getContext('2d',{willReadFrequently:true});
            Object.assign(paper.canvas,{width,height});
            paper.font=font(em,face);paper.fillText(text,left,above);
            const pixels=paper.getImageData(0,0,width,height).data;
            const covered=new Uint8Array(api.memory.buffer,out,width*height);
            for(let i=0;i<covered.length;i++)covered[i]=pixels[i*4+3];
            return paper.measureText(text).width;
        },
        rg_painting_paint(id,w,h,scale,start,ptr,len) {
            pictures.paint(id,w,h,scale,start,api.memory.buffer,ptr,len,api,systemPalette);
        },
        rg_painting_light:(id,part,wide,high,out)=>
            +pictures.light(id,part,wide,high,new Uint8Array(api.memory.buffer,out,wide*high*4)),
        rg_painting_drop:id=>pictures.drop(id),
        // The data is copied, since the memory of the module changes before the work is done.
        rg_request(number,what,id,a,b,ptr,len) {
            const data=new Uint8Array(api.memory.buffer,ptr,len).slice();
            if(what===11)return void navigator.vibrate?.(id===0?4:id===4?[20,60,20]:12);
            if(what===12)return void window.open(decode(data),'_blank','noopener,noreferrer');
            if(what===13)return void whole(id);
            if(what!==9)return requested(number,what,id,a,b,data);
            media.open(id,a,decode(data)).then(()=>answer(number,true,data),
                error=>answer(number,false,encoder.encode(error.message)));
        },
        rg_scene3d:(...args)=>scenes.call(api.memory.buffer,...args),
        rg_media:(id,what,value)=>media.act(id,what,value),
        // The day on the clock of the person.
        rg_epoch_days:()=>Math.floor((Date.now()-new Date().getTimezoneOffset()*60000)/86400000),
        rg_epoch_ms:()=>Date.now(),
        // Settings of the application. A browser may keep nothing for the page, or have no room.
        rg_saved_read(key,length,out,room) {
            let text=null;
            try { text=localStorage.getItem(string(key,length)); } catch {}
            if(text===null)return -1;
            const bytes=encoder.encode(text);
            if(room>=bytes.length)new Uint8Array(api.memory.buffer,out,room).set(bytes);
            return bytes.length;
        },
        rg_saved_write(key,length,ptr,len) {
            try { localStorage.setItem(string(key,length),string(ptr,len));return 1; } catch { return 0; }
        },
        rg_now_ms:()=>performance.now()
    }};
    // A compiled module is instantiated directly, so several mounts can share one compilation.
    if (url instanceof WebAssembly.Module) api=(await WebAssembly.instantiate(url,imports)).exports;
    else {
        const response=await fetch(url,{credentials:'same-origin'});
        if (!response.ok) throw Error('WASM load failed: '+response.status);
        const streaming=WebAssembly.instantiateStreaming && response.headers.get('Content-Type')?.split(';')[0]==='application/wasm';
        const result=await (streaming?WebAssembly.instantiateStreaming(response,imports):
            WebAssembly.instantiate(await response.arrayBuffer(),imports));
        module=result.module;
        api=result.instance.exports;
    }
    // Ordinary applications keep their opaque backing store.
    const alpha=module instanceof WebAssembly.Module &&
        WebAssembly.Module.imports(module).some(i=>i.module==='env'&&i.name==='rg_scene3d');
    const ctx=canvas.getContext('2d',{alpha});
    if (!ctx) throw Error('Canvas 2D unavailable');
    const paint=renderer(ctx,decode,{get:pictures.get,film:media.picture,scene:scenes.picture});
    function write(text,allocate=api.rg_buffer) {
        return put(encoder.encode(text),allocate);
    }
    function put(bytes,allocate=api.rg_buffer) {
        const ptr=allocate(bytes.length);
        if (!ptr && bytes.length) return false;
        new Uint8Array(api.memory.buffer,ptr,bytes.length).set(bytes);
        return true;
    }
    const forced=matchMedia('(forced-colors: active)');
    const coarse=matchMedia('(pointer: coarse)');
    let zoomX=1, zoomY=1, systemPalette;
    const motion=matchMedia('(prefers-reduced-motion: reduce)');
    const contrast=matchMedia('(prefers-contrast: more), (forced-colors: active)');
    const solid=matchMedia('(prefers-reduced-transparency: reduce)');
    api.rg_reduced_transparency?.(+solid.matches);
    api.rg_contrast?.(+contrast.matches);
    if(!write(route,api.rg_route)) throw Error('Route too long');
    api.rg_canvas_drawings?.();
    api.rg_init(+dark,+motion.matches);
    api.rg_access_beyond?.(1);
    const events=new AbortController();
    function fail(error){
        if(disposed)throw error;
        // A trapped module usually traps again on teardown. Report the first failure.
        try{destroy();}catch{}
        if(onError)onError(error);
        else throw error;
    }
    const on=(target,name,f,opts={})=>target.addEventListener(name,e=>{
        if(disposed || (!trusted(e) &&
            (target===canvas || target===editor || target===surface || target===tree)))return;
        try{f(e);}catch(error){fail(error);}
    },{...opts,signal:events.signal});
    // A film takes the whole screen: 1 a wide one, 2 another, 0 when it is over. Where a browser has
    // no such thing it fills the page.
    let film=0;
    function whole(kind) {
        film=kind;
        if(kind) root.requestFullscreen?.().then(()=>kind===1&&coarse.matches&&screen.orientation?.lock?.('landscape')).catch(()=>{});
        else if(document.fullscreenElement===root) document.exitFullscreen().catch(()=>{});
    }
    // The person left it with a key or a gesture of the browser.
    on(document,'fullscreenchange',()=>{
        if(film&&!document.fullscreenElement){film=0;dispatch(35,0,0,3);}
    });
    let parked=false, away=false, scheduled=0, resting=0, pause=0, last=0, flags=0, scale=1, disposed=false, wheelEnd, revision=-1, nodes=[];
    let byKey=false, click, escapeTab=false, escapes=0, chord=0, given='';
    let composition=false, session=0, editing=false, swap=false, drag, inertia=0;
    const cursors=['default','pointer','text','grab','grabbing','ew-resize','ns-resize','not-allowed','crosshair'];
    function request() {
        if(resting&&(flags&38)!==36)rest();
        if(!(flags&6)||scheduled||resting||disposed||parked||document.hidden)return;
        // Nobody sees it move. What is new is still painted once.
        if(away&&!(flags&2))return;
        // While something only waits, such as a caret between two blinks, the page sleeps.
        if((flags&38)===36){
            pause=api.rg_rest_ms?.()??80;
            resting=setTimeout(()=>{resting=0;scheduled=requestAnimationFrame(frame);},pause);
        }
        else scheduled=requestAnimationFrame(frame);
    }
    function rest(){
        clearTimeout(resting);resting=last=pause=0;
    }
    function send(kind,x=0,y=0,a=0,b=0,mods=0,text='') {
        try {return dispatch(kind,x,y,a,b,mods,text);}
        catch(error){fail(error);return 0;}
    }
    function refuse(kind,bytes){
        if(onInputRejected)onInputRejected(kind,bytes);
        else console.warn('Input too large for the application: '+bytes+' bytes');
        return 0;
    }
    function dispatch(kind,x,y,a,b,mods,text){
        if(disposed)return 0;
        if(text){
            let bytes=typeof text==='string'?encoder.encode(text):text;
            if(kind===23&&bytes.length>CHUNK){
                if(bytes.length>PASTE_LIMIT)return refuse(kind,bytes.length);
                for(;bytes.length>CHUNK;bytes=bytes.subarray(CHUNK)){
                    if(!put(bytes.subarray(0,CHUNK)))return 0;
                    api.rg_event(29,0,0,0,0,0);
                }
            }
            if(!put(bytes))return refuse(kind,bytes.length);
        }
        return settle(api.rg_event(kind,x,y,a,b,mods),kind);
    }
    /** Hands what was copied to the browser, and tells later whether the browser took it. */
    async function keep(){
        const copied=string(api.rg_clip(),api.rg_clip_size());
        const board=globalThis.navigator?.clipboard;
        if(!copied||!writeClipboard&&!board)return '';
        try{await(writeClipboard?writeClipboard(copied):board.writeText(copied));return copied;}
        catch(error){console.warn('Clipboard write refused',error);return '';}
    }
    function settle(result,kind){
        flags=result;
        // A press or key made the widget copy. The browser only allows the write right now.
        if(flags&16)keep();
        if(kind===1)canvas.style.cursor=cursors[api.rg_cursor()]||'default';
        request();
        onActivity?.(api,send);
        return flags;
    }
    // Whether a screen reader is in use. The page is not told: it shows by acting on the elements
    // that are only for it. From then on the editor holds the text of its field, to be read.
    let reading=false, shared, stood, lent;
    // An iPhone corrects words, begins sentences with a capital and offers the next word where the
    // editor holds what was written. The keyboards of Android do that in a composition of their own,
    // and would compose a word they find there a second time.
    let prose=false;
    const LONG=1<<16;
    const sync=accessibility(tree,(...event)=>{
        const result=send(...event);
        // A phone opens its keyboard only inside of the press.
        if(event[0]===16&&!disposed)draw();
        return result;
    },e=>trusted(e)&&!(e.type==='click'&&e.timeStamp-touched<700),say,()=>{reading=true;reachable(true);});
    // A reader finds what is under an exploring finger as a touch would, and only the elements have
    // words. So on a touch screen they lie over the picture for whoever has a reader, and for
    // everybody until the first touch without one. A touch that meets them goes to the picture.
    let touched=-Infinity;
    function reachable(yes){tree.style.pointerEvents=yes&&coarse.matches?'auto':'';}
    reachable(true);
    /** Puts the editor where its field is and gives it the words and states of that. */
    function lend(n){
        const place=n&&sync.element(n.id);
        editor.setAttribute('aria-label',n?.label||'Text input');
        for(const [name,value] of [['description',n?.description],['placeholder',n?.hint],['invalid',n?.invalid],
            ['required',n?.required],['readonly',n?.readonly]])
            if(value)editor.setAttribute('aria-'+name,value);else editor.removeAttribute('aria-'+name);
        if(!reading)mirror();
        if(!reading||!place)return;
        // The field and the editor are one thing. Reading goes on from it to what follows.
        lent=place;
        place.setAttribute('aria-hidden','true');
        if(place.nextSibling!==editor){swap=true;place.after(editor);swap=false;}
        editor.dataset.stays=1;
        Object.assign(editor.style,{left:place.style.left,top:place.style.top,width:place.style.width,height:place.style.height});
        mirror();
    }
    /** Takes the editor out of the elements before they change under it. */
    function giveBack(kept){
        if(lent&&lent!==kept){lent.removeAttribute('aria-hidden');lent=null;}
        if(kept||editor.parentNode===surface)return;
        swap=true;surface.append(editor);swap=false;
        for(const name of ['left','top','width','height'])editor.style[name]='';
    }
    /** The text of the field and what is selected in it, as a screen reader or a phone reads them. */
    function mirror(){
        if(!reading&&!prose||composition||!api.rg_document||!api.rg_selection)return;
        // Marked words are replaced by what is typed, and a phone would draw its own marks.
        if(!reading&&(api.rg_document_size()>LONG||api.rg_selection(0)!==api.rg_selection(1)))return empty();
        const text=string(api.rg_document(),api.rg_document_size());
        if(editor.value!==text)editor.value=text;
        heard=shared=text;
        // Safari gives the focus to a field that is told its selection.
        if(!reading&&document.activeElement!==editor)return;
        const from=api.rg_selection(0), to=api.rg_selection(1);
        if(from>=0&&(editor.selectionStart!==from||editor.selectionEnd!==to))editor.setSelectionRange(from,to);
    }
    // A tap or the application ended the composition, and kept what was shown. The browser would go
    // on with the same word, so it leaves the editor for a moment.
    function drop(){
        composition=false;
        if(document.activeElement!==editor)return;
        swap=true;editor.blur();editor.value='';editor.focus({preventScroll:true});swap=false;
    }
    // A page and the field in it both have the keyboard. The field comes later.
    const here=()=>nodes.findLast(n=>n.focused);
    function draw(){
        flags=api.rg_frame();
        const mine=surface.contains(document.activeElement);
        if(flags&2) {
            const ptr=api.rg_data(),len=api.rg_size();
            const areas=news(api);
            if(!areas||areas.length)paint(api.memory.buffer,ptr,len,scale,api,systemPalette,false,areas);
            if(fit)grow();
            const current=api.rg_access_revision();
            if(current!==revision){
                nodes=JSON.parse(string(api.rg_access(),api.rg_access_size()));
                const at=here(), place=at&&sync.element(at.id);
                giveBack(lent&&lent===place?place:null);
                sync.focused=at?.id;
                // Revealing the next Tab stop can detach the previous one.
                // Its temporary blur belongs to this redraw. Sending FocusLost
                // here would clear the keyboard focus Rust just advanced.
                const swapping=swap;
                swap=true;
                try{sync(nodes);}finally{swap=swapping;}
                revision=current;
            }
            editing=!!(flags&8);
            const id=api.rg_editor_id?.()??0;
            if(composition&&id!==session)drop();
            session=id;
            // Without a field it is an empty box that nobody can use.
            if(editing)editor.removeAttribute('aria-hidden');else editor.setAttribute('aria-hidden','true');
            fingers?.follow();
            const at=here();
            if(editing) {
                keys(api.rg_editor_kind?.()??0);
                editor.style.left=api.rg_caret(0)*zoomX+'px';editor.style.top=api.rg_caret(1)*zoomY+'px';
                lend(field.test(at?.role)||at?.role==='ComboBox'?at:null);
            }
            if(mine&&!composition){
                const active=document.activeElement, moved=at?.id!==stood;
                stood=at?.id;
                // With the keyboard on a control the browser stands on its element, so that a screen
                // reader says which one it is. A finger or the mouse leaves it on the picture. Who
                // went to another element stays there until the application itself goes on.
                const element=(byKey||reading)&&at?.interactive?sync.element(at.id):null;
                const stays=!editing&&active!==editor&&tree.contains(active)&&!moved;
                const want=editing?editor:element??canvas;
                if(active!==want&&!stays){
                    if(want===element)sync.move(want);
                    else want.focus({preventScroll:true});
                }
            }
        }
        flags &= ~2;
        leaves();
        onActivity?.(api,send);
        request();
    }
    function frame(now){
        scheduled=0;
        if(disposed)return;
        try{
            if(flags&4) flags=api.rg_event(0,0,0,last?Math.min(pause+100,now-last):0,0,0);
            draw(); last=scheduled||resting?now:0;
        }catch(error){fail(error);}
    }
    // What the keyboard of a phone offers. Its key for a new line stays one where Enter sends.
    let kind=-1, stale=false;
    function keys(now){
        if(now===kind)return;
        kind=now;stale=true;
        const words=now===1||now===2;
        prose=words&&apple&&coarse.matches;
        if(!prose&&!reading)empty();
        editor.autocapitalize=prose?'sentences':'off';
        editor.setAttribute('autocorrect',prose?'on':'off');
        editor.spellcheck=prose;
        editor.inputMode={5:'email',6:'url',7:'decimal',8:'numeric'}[now]??'text';
        editor.enterKeyHint=words||now===3?'enter':'done';
        editor.autocomplete=now===8?'one-time-code':'off';
    }
    // The keyboard of a phone lies over the page. The application ends above it.
    const view=globalThis.visualViewport;
    let covered=0;
    // An iPhone moves the whole page to show the field, also when the application already ends above
    // the keyboard, and leaves it there. A page with nothing to scroll belongs at its top.
    function settled(){
        const page=document.documentElement;
        if(apple&&editing&&coarse.matches&&window.scrollY&&page.scrollHeight<=page.clientHeight+1)window.scrollTo(0,0);
    }
    function keyboard(){
        const page=document.documentElement?.clientHeight??0;
        let over=view&&editing&&coarse.matches&&view.scale<1.05?page-view.height:0;
        if(apple&&view){
            // Small both ways it is being turned: with a keyboard taken off, the field would have no
            // room for a moment, and its keyboard would close.
            if(page<500&&view.width<500)over=0;
            // Turned, or on its side, it often tells of nothing but the bar above its keyboard. The
            // words would be behind the keys, so the usual height is taken instead.
            else if(over>40&&over<=100&&Math.min(page,view.width)<500)over=page*(page<500?.62:.46);
        }
        const end=over>100?surface.getBoundingClientRect().bottom-view.offsetTop-page+over:0;
        const now=Math.round(Math.max(0,Math.min(over,end))/zoomY);
        if(now===covered||disposed||!api.rg_insets)return;
        covered=now;
        flags=api.rg_insets(0,0,0,0,now);
        draw();
    }
    // As high as what it shows, so that the page around it is the only thing that scrolls.
    function grow(){
        const height=Math.ceil(api.rg_fit(surface.clientWidth/zoomX)*zoomY)+'px';
        if(height!=='0px'&&surface.style.height!==height)surface.style.height=height;
    }
    let previousSize, wide=0, tall=0;
    function resize() {
        const width=surface.clientWidth, height=surface.clientHeight;
        if(!width || !height || disposed)return;
        // Scale all geometry with the root text preference, keeping at least
        // one compact viewport. Browser page zoom and pinch remain available.
        // The keyboard of a phone takes height, and letters must not change size with it.
        if(width!==wide||!coarse.matches)tall=0;
        wide=width;tall=Math.max(tall,height);
        const zoom=Math.max(1,Math.min(unit.getBoundingClientRect().width/16,width/320,tall/320));
        const w=Math.round(width/zoom), h=Math.round(height/zoom);
        zoomX=width/w;zoomY=height/h;
        scale=Math.max(1,Math.min(4,(devicePixelRatio||1)*zoom,Math.sqrt(16000000/(w*h))));
        const small=compact ? !!compact(w,h,coarse.matches) : w<600||coarse.matches;
        const size=[width,height,w,h,scale,small,forced.matches];
        // A window resize and both observers often report one change.
        if(previousSize && size.every((v,i)=>v===previousSize[i]))return;
        previousSize=size;
        canvas.width=Math.round(w*scale);canvas.height=Math.round(h*scale);
        tree.style.width=w+'px';tree.style.height=h+'px';
        tree.style.transform='scale('+zoomX+','+zoomY+')';
        const style=forced.matches?getComputedStyle(surface):null;
        systemPalette=style?{ink:style.color,paper:style.backgroundColor}:null;
        // The colors of the system are found by the first command, which only a whole frame has.
        api.rg_patches?.(+!systemPalette);
        flags=api.rg_resize(w,h,scale,+small);
        draw();
        // Where the application ends has changed, and the keyboard is where it was.
        keyboard();
    }
    // Everything is painted once more, since what stands on the canvas may be gone.
    function again() {
        if(disposed||parked||!previousSize)return;
        if(!api.rg_patches)return request();
        api.rg_patches(+!systemPalette);
        draw();
    }
    const mods=e=>+e.shiftKey|(+e.ctrlKey<<1)|(+e.altKey<<2)|(+e.metaKey<<3)|((e.location===3)<<4);
    const point=e=>{const r=canvas.getBoundingClientRect();return [(e.clientX-r.left)/zoomX,(e.clientY-r.top)/zoomY];};
    const key=(k,name,e)=>send(k,0,0,0,0,e?mods(e):0,name);
    const text=s=>send(9,0,0,0,0,0,s);
    // A phone that takes dictation puts whole words into the editor and changes the last ones as
    // it understands more. They stay there until a key, a finger or the focus ends it, and only
    // what is different goes on. In an emptied editor each change would come as new words.
    let heard='';
    // Backspace takes the vowels of Hebrew and Arabic from their letter one by one.
    const signs=s=>globalThis.Intl?.Segmenter?[...new Intl.Segmenter().segment(s)].flatMap(({segment:l})=>
        /[\u0590-\u08ff\ufb1d-\ufefc]/.test(l)?[...l]:l):[...s];
    function hear(){
        if((reading||prose)&&shared!=null)return amend();
        const was=signs(heard), now=signs(editor.value);
        let same=0;
        while(same<was.length&&was[same]===now[same])same++;
        for(let left=was.length;left>same;left--)key(7,'Backspace');
        if(now.length>same)text(now.slice(same).join(''));
        heard=editor.value;
    }
    /** The editor holds all of the text. Only what is different goes on, in its place. */
    function amend(){
        const was=shared, now=editor.value, most=Math.min(was.length,now.length);
        let from=0, end=0;
        while(from<most&&was[from]===now[from])from++;
        while(end<most-from&&was[was.length-1-end]===now[now.length-1-end])end++;
        send(34,from,was.length-end);
        if(now.length-end>from)text(now.slice(from,now.length-end));
        else if(was.length-end>from)key(7,'Backspace');
        // Only a part of a word may have changed, and the caret stands behind all of it.
        const {selectionStart:at,selectionEnd:to}=editor;
        if(at!==now.length-end||to!==at)send(34,at,to);
        heard=shared=now;
    }
    // The editor holds the text for a reader. What comes next is put into it, so it has to be right.
    function catchUp(){if((reading||prose)&&editing&&!disposed)draw();}
    function forget(){
        if((reading||prose)&&editing)return;
        empty();
    }
    function empty(){
        heard=editor.value='';
        shared=undefined;
    }
    function stopInertia(){
        if(inertia) {cancelAnimationFrame(inertia);inertia=0;send(6);}
    }
    // A finger held still takes hold of what is under it, and carries it from then on.
    function hold(d){
        clearTimeout(d.wait);
        if(drag!==d||d.scroll)return false;
        return d.held??=!!(send(32,d.x,d.y)&1);
    }
    const under=(x,y)=>nodes.filter(n=>!n.off&&x>=n.x&&x<n.x+n.w&&y>=n.y&&y<n.y+n.h);
    const clipboard={
        copy:()=>{if((send(24)&17)===1)keep();},
        // The words go away only once the browser holds them, and only if they are still the
        // marked ones: it may have asked for permission in between.
        cut:async()=>{
            const taken=(send(24)&17)===1&&await keep();
            if(taken&&!disposed&&send(24)&1&&string(api.rg_clip(),api.rg_clip_size())===taken)send(25);
        },
        paste:words=>send(23,0,0,0,0,0,words),
        read:readClipboard??(navigator.clipboard?.readText&&(()=>navigator.clipboard.readText())),
        writable:!!(writeClipboard||navigator.clipboard),
        // What a shell wrote cannot be cut, and the shortcut for all of it moves the caret there.
        shell:(x,y)=>under(x,y).some(n=>n.role==='Terminal'),
        empty:(x,y)=>under(x,y).some(n=>/TextBox$|SearchBox$/.test(n.role)&&!n.value),
        all:()=>{send(7,0,0,0,0,mac?8:2,'a');send(8,0,0,0,0,mac?8:2,'a');}
    };
    const fingers=!touchDrag&&api.rg_touch?touches({api,surface,canvas,apple,labels,point,...clipboard,
        zoom:()=>[zoomX,zoomY],
        accept:result=>settle(result,0)
    }):null;
    if(fingers)for(const kind of ['touchstart','touchmove'])on(surface,kind,fingers.keep,{passive:false});
    const typable=(x,y)=>under(x,y).some(n=>/TextBox$|SearchBox$|^Terminal$/.test(n.role));
    const clicks=textMenu({surface,canvas,labels,mac,...clipboard,typable,
        some:()=>(send(24)&17)===1&&api.rg_clip_size()>0,
        back:()=>(editing?editor:canvas).focus({preventScroll:true})});
    // A pen scrolls on a phone or tablet like a finger. Beside a mouse it draws and selects.
    const finger=e=>fingers&&(e.pointerType==='touch'||e.pointerType==='pen'&&coarse.matches&&
        (e.type==='pointerdown'||fingers.has(e)));
    // How hard a pen presses, before what it does. An app built before this has no ear for it.
    const ink=e=>api.rg_pen?.(e.pointerType==='pen'?e.pressure:-1);
    on(tree,'pointerdown',e=>{
        touched=e.timeStamp;
        // A reader that acts with a touch puts it in the very middle.
        const at=e.target.getBoundingClientRect();
        if(Math.hypot(e.clientX-(at.left+at.right)/2,e.clientY-(at.top+at.bottom)/2)<1)reading=true;
        if(!reading)reachable(false);
        canvas.setPointerCapture(e.pointerId);
        press(e);
    });
    // Safari ends a short tap where it began, before the picture has the finger.
    on(tree,'pointermove',e=>{if(e.pointerType==='mouse'&&!reading)reachable(false);move(e);});
    on(tree,'pointerup',release);on(tree,'pointercancel',release);
    on(canvas,'pointerdown',press);
    function press(e){
        ink(e);
        // The frame around the application is for people who come here with a key.
        canvas.style.outline='none';
        if(finger(e)){
            e.preventDefault();stopInertia();forget();
            if(!surface.contains(document.activeElement))canvas.focus({preventScroll:true});
            // Every browser keeps a finger where it came down, but not a pen.
            if(e.pointerType==='pen')canvas.setPointerCapture(e.pointerId);
            return void fingers.pass(e,0);
        }
        if(!e.isPrimary)return;
        e.preventDefault();stopInertia();forget();
        const [x,y]=point(e);
        const touch=e.pointerType==='touch';
        const hit=n=>!n.off&&x>=n.x&&x<n.x+n.w&&y>=n.y&&y<n.y+n.h;
        const slide=touch && nodes.some(n=>n.role==='Slider'&&hit(n));
        // Editors retain deferred taps, so a swipe over text never moves the caret.
        const direct=touch && touchDrag && !slide && !nodes.some(n=>/^(MultilineTextBox|TextBox|SearchBox)$/.test(n.role)&&hit(n));
        drag={x,y,px:x,py:y,time:e.timeStamp,touch,slide,direct,scroll:false,vx:0,vy:0};
        if(canvas.hasPointerCapture(e.pointerId)||e.isTrusted)canvas.setPointerCapture(e.pointerId);
        if(!editing)canvas.focus({preventScroll:true});
        // Safari on a phone says nothing about a long press.
        if(touch&&!slide&&!direct){const d=drag;d.wait=setTimeout(()=>hold(d),550);}
        if(direct)send(2,x,y,0,0,mods(e));
        else if(!touch||slide) {
            send(2,x,y,e.button,0,mods(e));
            const repeat=click&&click.button===e.button&&e.timeStamp-click.at<450&&Math.hypot(x-click.x,y-click.y)<5;
            click={x,y,button:e.button,at:e.timeStamp,count:repeat?click.count+1:1};
            if(click.count>1)send(19,x,y,e.button,click.count,mods(e));
        }
    }
    on(canvas,'pointermove',move);
    function move(e){
        ink(e);
        if(finger(e))return void fingers.pass(e,1);
        if(!e.isPrimary)return;
        const [x,y]=point(e);
        if(drag?.held) {
            if(drag.moved||Math.hypot(x-drag.x,y-drag.y)>=7){drag.moved=true;send(1,x,y);}
        }else if(drag?.touch&&!drag.slide) {
            const d=drag;
            if(!d.scroll) {
                const ax=Math.abs(x-d.x), ay=Math.abs(y-d.y);
                if((d.direct?Math.max(ax,ay):Math.hypot(ax,ay))<7)return;
                d.scroll=true; d.horizontal=ax>ay;
                if(!d.direct)send(5,d.x,d.y);
            }
            const dt=Math.max(1,e.timeStamp-d.time);
            const dx=d.horizontal?d.px-x:0, dy=d.horizontal?0:d.py-y;
            if(d.direct)send(1,d.horizontal?x:d.x,d.horizontal?d.y:y);
            else send(4,d.x,d.y,dx,dy);
            d.vx=dx/dt;d.vy=dy/dt;d.px=x;d.py=y;d.time=e.timeStamp;
        }else send(1,x,y);
    }
    function release(e){
        // The browser says a click when the finger leaves, however long it stayed.
        if(e.pointerType!=='mouse')touched=e.timeStamp;
        ink(e);
        if(finger(e)){
            fingers.pass(e,e.type==='pointerup'?2:3);
            draw();
            // Only a tap on text asks for the keyboard, and only inside of it a browser opens one.
            if(e.type==='pointerup'&&fingers.typed()){
                // Safari changes the keys only for a field that gets the focus.
                if(apple&&stale&&document.activeElement===editor){swap=true;editor.blur();}
                (editing?editor:canvas).focus({preventScroll:true});
                stale=swap=false;
                if(editing)navigator.virtualKeyboard?.show?.();
            }
            return;
        }
        if(!drag||!e.isPrimary)return;
        const [x,y]=point(e), d=drag;
        drag=null;
        const cancel=e.type!=='pointerup';
        clearTimeout(d.wait);
        if(d.held){
            if(d.moved)send(3,cancel?-1:x,cancel?-1:y,0,0,mods(e));
            return;
        }
        if(d.direct && (d.scroll||cancel)){
            // Only the widget moves content during contact. Momentum can start after lift.
            send(3,cancel?-1:d.horizontal?x:d.x,cancel?-1:d.horizontal?d.y:y,0,0,mods(e));
            if(cancel||d.horizontal||motion.matches||e.timeStamp-d.time>75||!d.vy)return;
            send(5,d.x,d.y);
        }
        if(d.scroll){
            if(cancel||motion.matches||e.timeStamp-d.time>75)return send(6,d.x,d.y);
            let prev=performance.now();
            function coast(now){
                const dt=Math.max(1,Math.min(now-prev,32));prev=now;
                const decay=Math.exp(-dt/230);
                d.vx*=decay;d.vy*=decay;
                if(Math.hypot(d.vx,d.vy)<0.025)return stopInertia();
                send(4,d.x,d.y,d.vx*dt,d.vy*dt);
                inertia=requestAnimationFrame(coast);
            }
            inertia=requestAnimationFrame(coast);
            return;
        }
        if(d.touch&&!d.slide&&!d.direct){
            if(cancel)return;
            send(2,d.x,d.y,0,0,mods(e));
        }
        send(3,cancel?-1:x,cancel?-1:y,e.button,0,mods(e));
        // Mobile keyboards require focus inside a trusted gesture.
        if(!cancel){draw();(editing?editor:canvas).focus({preventScroll:true});}
    }
    on(canvas,'pointerup',release);on(canvas,'pointercancel',release);
    // iOS sends a tap's mouse events after pointerup, to whatever is under the finger by then.
    // Their default action would take focus from the field the tap opened and close the keyboard.
    let pressed=false;
    on(window,'pointerdown',e=>{pressed=e.target===canvas||tree.contains(e.target);},{capture:true});
    on(window,'mousedown',e=>{if(pressed)e.preventDefault();},{capture:true});
    on(canvas,'pointerleave',e=>{if(!drag&&!finger(e))send(1,-1,-1);});
    for(const under of [canvas,tree])on(under,'contextmenu',e=>{
        if(fingers&&(fingers.down()||finger(e)))return void e.preventDefault();
        if(drag?.wait){if(hold(drag))e.preventDefault();return;}
        if(drag?.direct || (touchDrag&&e.pointerType==='touch') || (send(18,...point(e))&1)||clicks.open(e,...point(e)))e.preventDefault();
    });
    for(const under of [canvas,tree])on(under,'wheel',e=>{
        const [x,y]=point(e);
        if(e.ctrlKey){
            // A pinch on a touchpad comes as this. It belongs to a view that zooms, and else to the browser.
            if(!api.rg_view_at?.(x,y))return;
            e.preventDefault();
            const way=Math.max(-50,Math.min(50,e.deltaMode?e.deltaY*16:e.deltaY));
            return void send(22,x,y,Math.exp(-way/100)-1);
        }
        const unit=e.deltaMode===1?16:e.deltaMode===2?surface.clientHeight/zoomY:1/zoomY;
        if(!wheelEnd)send(5,x,y);
        const horizontal=e.shiftKey&&!e.deltaX;
        const result=send(4,x,y,(horizontal?e.deltaY:e.deltaX)*unit,horizontal?0:e.deltaY*unit,mods(e));
        if(result&1)e.preventDefault();
        clearTimeout(wheelEnd);
        wheelEnd=setTimeout(()=>{wheelEnd=0;send(6,x,y);},110);
    },{passive:false});
    // Safari on a Mac has events of its own for it, with the size since the pinch began.
    let size=1;
    for(const under of [canvas,tree])for(const kind of ['gesturestart','gesturechange'])on(under,kind,e=>{
        const [x,y]=point(e);
        if(fingers?.down()||!api.rg_view_at?.(x,y))return;
        e.preventDefault();
        if(kind==='gesturechange')send(22,x,y,e.scale/size-1);
        size=kind==='gesturechange'?e.scale:1;
    },{passive:false});
    on(surface,'pointerdown',()=>{byKey=false;},{capture:true});
    on(surface,'keydown',e=>{
        canvas.style.outline='';
        byKey=true;given='';
        if(e.isComposing||composition)return;
        // The phone takes back a letter itself, and with it a word it had corrected.
        if(prose&&!reading&&heard&&e.key==='Backspace'&&!e.metaKey&&!e.altKey&&!e.ctrlKey)return;
        forget();
        // Leave the browser's own clipboard shortcuts to raise clipboard events. On a Mac
        // those use Command, so Control+C, V and X are ordinary keys.
        if(/^[cvx]$/i.test(e.key)&&(e.metaKey||(!mac&&e.ctrlKey))){
            // Remember a typed Ctrl+C or Ctrl+X: a terminal needs it as a control byte.
            chord=!mac&&e.ctrlKey&&!e.metaKey&&!e.shiftKey&&!e.altKey&&/^[cx]$/i.test(e.key)?2:0;
            return;
        }
        // Escape followed by Tab exits, and Escape twice does so even when a widget, such
        // as a terminal, takes Escape for itself. Decided here, before Rust sees Tab.
        if(e.key==='Tab'&&escapeTab){
            escapeTab=false;escapes=0;
            // Step behind the canvas first, so Shift+Tab does not land on it again.
            if(e.shiftKey&&e.target===editor)canvas.focus({preventScroll:true});
            return;
        }
        if(e.key==='Enter'&&kind===2&&covered>0&&editing)return;
        given=keyName(e);
        const r=key(7,given,e);
        if(!/^(Shift|Control|Alt|Meta)$/.test(e.key)){
            escapes=e.key==='Escape'?escapes+1:0;
            escapeTab=e.key==='Escape'&&(!(r&1)||escapes>1);
        }
        if(r&1){e.preventDefault();catchUp();}
        if(!editing && !e.ctrlKey && !e.metaKey && [...e.key].length===1 && !(r&1))text(e.key);
    });
    on(surface,'keyup',e=>{chord=0;if(!e.isComposing)key(8,keyName(e),e);});
    on(editor,'focus',()=>{if(prose&&!reading&&!disposed)mirror();});
    on(editor,'compositionstart',()=>{composition=true;heard='';send(10);});
    on(editor,'compositionupdate',e=>{if(composition)send(11,0,0,0,0,0,e.data);});
    on(editor,'compositionend',e=>{if(!composition)return;composition=false;send(e.data?12:13,0,0,0,0,0,e.data);editor.value='';});
    on(editor,'beforeinput',e=>{
        if(e.isComposing||composition||!e.cancelable)return;
        const command={deleteContentBackward:'Backspace',deleteContentForward:'Delete',insertLineBreak:'Enter',insertParagraph:'Enter'}[e.inputType];
        // What was heard is changed in the editor first.
        if((heard||prose&&shared===''&&!command)&&command!=='Enter')return;
        if(command){
            forget();e.preventDefault();
            // Rust had this key already and let the browser go on with it.
            if(command===given){given='';return;}
            // Where Enter sends, the key of a phone for a new line has to be one.
            send(7,0,0,0,0,+(command==='Enter'&&kind===2&&covered>0),command);
        }
        else if(e.inputType==='insertText'&&signs(e.data??'').length===1){e.preventDefault();text(e.data);}
        else return;
        catchUp();
    });
    // A screen reader moves the caret in the editor, and so does a finger on the space bar.
    on(document,'selectionchange',()=>{
        if(!reading&&!prose||composition||document.activeElement!==editor||editor.value!==shared||!api.rg_selection)return;
        const from=editor.selectionStart, to=editor.selectionEnd;
        if(from!==api.rg_selection(0)||to!==api.rg_selection(1))send(34,from,to);
    });
    on(editor,'input',e=>{if(!composition&&!e.isComposing)hear();});
    const transfer=(op,e)=>{
        if(!e.clipboardData)return;
        const typed=op==='paste'?0:chord;
        chord=0;
        const result=send(op==='paste'?23:op==='copy'?24:25,0,0,0,0,typed,op==='paste'?e.clipboardData.getData('text/plain'):'');
        if(result&1){
            if(op!=='paste'){
                // Handled with nothing copied, such as ^C: keep what the clipboard holds.
                const copied=string(api.rg_clip(),api.rg_clip_size());
                if(!copied)return;
                e.clipboardData.setData('text/plain',copied);
            }
            e.preventDefault();
        }
    };
    for(const op of ['copy','cut','paste']){
        on(surface,op,e=>transfer(op,e));
        // Firefox tells the page instead while the picture has the keyboard, since nothing on the page
        // is marked. Left to itself it would copy nothing, or stray words of the page.
        on(document,op,e=>{
            const focus=document.activeElement;
            if(e.target===document.body&&(focus===canvas||focus===editor))transfer(op,e);
        });
    }
    // A browser leaves the page to show a dropped file unless the page takes it.
    let dragged=false;
    function dragging(e,phase){
        const holds=e.dataTransfer?.types??[], own=[...holds].includes('Files');
        if(!own&&![...holds].includes('text/plain'))return;
        const taken=send(31,...point(e),phase)&1;
        if(taken||own)e.preventDefault();
        e.dataTransfer.dropEffect=taken?'copy':'none';
    }
    on(surface,'dragenter',e=>{dragging(e,+dragged);dragged=true;});
    on(surface,'dragover',e=>dragging(e,1));
    on(surface,'dragleave',e=>{
        if(surface.contains(e.relatedTarget))return;
        dragged=false;send(31,-1,-1,2);
    });
    on(surface,'drop',e=>{
        dragged=false;
        const rows=files.dropped(e.dataTransfer), words=rows.length?'':e.dataTransfer.getData('text/plain');
        const data=encoder.encode(JSON.stringify({files:rows,text:words}));
        const own=[...e.dataTransfer.types??[]].includes('Files');
        if((send(31,...point(e),3,0,0,data)&1)||own)e.preventDefault();
    });
    on(surface,'focusin',e=>{if(!swap&&!surface.contains(e.relatedTarget))send(15);});
    on(surface,'focusout',e=>{if(!swap&&!surface.contains(e.relatedTarget)){
        // Whoever goes elsewhere in the middle of a word keeps it, which event 14 sees to.
        composition=false;
        forget();
        stopInertia();drag=null;send(14);
    }});
    on(document,'visibilitychange',()=>{
        if(document.hidden){stopInertia();cancelAnimationFrame(scheduled);scheduled=0;rest();}
        // A phone may have taken the canvas away in the meantime.
        else again();
    });
    on(canvas,'contextrestored',again);
    on(window,'resize',resize);
    if(view)for(const name of ['resize','scroll'])on(view,name,keyboard);
    on(window,'scroll',settled);
    // The button or gesture of a phone that goes back closes what is open before it leaves the page.
    // It needs an entry in the history of the page, so the page has to want it.
    let entry=false, dropped=false;
    function leaves(){
        if(!back||!api.rg_touch_info||disposed)return;
        const can=!!(api.rg_touch_info(0)&32);
        if(can&&!entry){entry=true;history.pushState({...history.state,rustyGui:true},'');}
        else if(!can&&entry){entry=false;dropped=true;history.back();}
    }
    on(window,'popstate',e=>{
        if(dropped){dropped=false;return;}
        if(!entry)return;
        entry=false;
        send(35,0,0,3);
    });
    // The next event draws with it.
    on(solid,'change',()=>{api.rg_reduced_transparency?.(+solid.matches);send(20,0,0,+motion.matches);});
    on(contrast,'change',()=>{api.rg_contrast?.(+contrast.matches);send(20,0,0,+motion.matches);});
    on(motion,'change',()=>{
        if(motion.matches)stopInertia();
        send(20,0,0,+motion.matches);
    });
    on(forced,'change',resize);
    on(coarse,'change',()=>{reachable(true);resize();});
    const observer=new ResizeObserver(()=>{try{resize();}catch(error){fail(error);}});
    // Scrolled out of the window it stands still, as on a hidden page.
    const eye=globalThis.IntersectionObserver&&new IntersectionObserver(seen=>{
        away=!seen.at(-1).isIntersecting;
        if(!away)request();
    });
    const previous=[...root.childNodes];
    root.replaceChildren(surface);
    function destroy(){
        if(disposed)return;
        disposed=true;clearTimeout(wake);fingers?.clear();clicks.close();events.abort();observer.disconnect();eye?.disconnect();clearTimeout(wheelEnd);
        cancelAnimationFrame(scheduled);rest();cancelAnimationFrame(inertia);
        try{api.rg_destroy();}
        finally{scenes.clear();pictures.clear();media.clear();if(ownFiles)files.clear();if(surface.parentNode===root)root.replaceChildren(...previous);}
    }
    try {resize();observer.observe(surface);observer.observe(unit);eye?.observe(surface);}
    catch(error){try{destroy();}catch{}throw error;}
    // A page can park a mounted application off the DOM, then show it with
    // its edits intact. Lay it out before exposing the first frame again.
    function park() {
        parked=true;
        cancelAnimationFrame(scheduled);scheduled=0;rest();
        stopInertia();
    }
    function resume(route, choices) {
        parked=false;
        if(choices)send(36,0,0,0,0,0,choices);
        if(route)send(37,0,0,0,0,0,route);
        previousSize=undefined;
        resize();
    }
    return {destroy,park,resume};
}

// The menu a mouse gets for text. What the application draws is a picture to the browser, whose own
// menu would offer to save that.
function textMenu({surface,canvas,labels,mac,copy,cut,paste,read,writable,shell,empty,all,typable,some,back}){
    let menu, off;
    function close(){
        if(!menu)return;
        off.abort();
        const held=menu.contains(document.activeElement);
        menu.remove();menu=null;
        if(held)back();
    }
    function open(e,x,y){
        close();
        const typed=typable(x,y), marked=writable&&some(), rows=[];
        const row=(name,key,act)=>rows.push([name,mac?'\u2318'+key:'Ctrl+'+key,act]);
        if(typed&&marked&&!shell(x,y))row(labels.cut??'Cut','X',cut);
        if(marked)row(labels.copy??'Copy','C',copy);
        if(typed&&read)row(labels.paste??'Paste','V',async()=>{
            try{const words=await read();if(words)paste(words);}
            catch(error){console.warn('Clipboard read refused',error);}
        });
        if(typed&&!shell(x,y)&&!empty(x,y))row(labels.selectAll??'Select all','A',all);
        if(!rows.length)return false;
        menu=document.createElement('div');
        menu.setAttribute('role','menu');
        menu.setAttribute('aria-label',labels.menu??'Selected text');
        const [red,green,blue]=canvas.getContext('2d').getImageData(0,0,1,1).data;
        const dark=red*.3+green*.6+blue*.1<128;
        Object.assign(menu.style,{position:'absolute',display:'grid',zIndex:'1',minWidth:'168px',padding:'4px',
            colorScheme:dark?'dark':'light',background:'Canvas',color:'CanvasText',border:'1px solid GrayText',
            borderRadius:'8px',boxShadow:'0 4px 16px rgb(0 0 0 / .3)',userSelect:'none'});
        for(const [name,key,act] of rows){
            const item=document.createElement('button'), hint=document.createElement('span');
            item.type='button';item.textContent=name;hint.textContent=key;
            item.setAttribute('role','menuitem');
            hint.setAttribute('aria-hidden','true');
            hint.style.opacity='.65';
            Object.assign(item.style,{font:'13px system-ui',color:'inherit',background:'none',border:'none',borderRadius:'4px',
                display:'flex',justifyContent:'space-between',gap:'24px',padding:'6px 10px',textAlign:'start',cursor:'default',outline:'none'});
            // One row is lit, whether a mouse or a key led there.
            item.addEventListener('focus',()=>Object.assign(item.style,{background:'Highlight',color:'HighlightText'}));
            item.addEventListener('blur',()=>Object.assign(item.style,{background:'none',color:'inherit'}));
            item.addEventListener('pointermove',()=>item.focus({preventScroll:true}));
            item.addEventListener('click',()=>{close();act();});
            item.append(hint);
            menu.append(item);
        }
        surface.append(menu);
        const box=surface.getBoundingClientRect();
        const fit=(at,size,room)=>Math.max(4,at+size+4>room?Math.min(at-size,room-size-4):at)+'px';
        Object.assign(menu.style,{left:fit(e.clientX-box.left,menu.offsetWidth,surface.clientWidth),
            top:fit(e.clientY-box.top,menu.offsetHeight,surface.clientHeight)});
        off=new AbortController();
        const {signal}=off;
        // Nothing of this is for the application behind the menu.
        for(const kind of ['keydown','keyup'])menu.addEventListener(kind,e=>e.stopPropagation(),{signal});
        menu.addEventListener('contextmenu',e=>e.preventDefault(),{signal});
        menu.addEventListener('keydown',e=>{
            const items=[...menu.childNodes], at=items.indexOf(document.activeElement);
            const to={ArrowDown:at+1,ArrowUp:at-1,Home:0,End:-1}[e.key];
            if(to!==undefined)items.at(to%items.length).focus();
            else if(e.key==='Escape'||e.key==='Tab')close();
            else return;
            e.preventDefault();
        },{signal});
        for(const kind of ['pointerdown','wheel','blur','resize'])globalThis.window?.addEventListener(kind,e=>{
            // The field behind it loses the keyboard to the menu, which is no reason to close.
            if(kind==='blur'?e.target===globalThis.window:!menu.contains(e.target))close();
        },{signal,capture:true,passive:true});
        menu.childNodes[0].focus({preventScroll:true});
        return true;
    }
    return {open,close};
}

// Fingers go to Rust as they are, which knows what is under them, and scrolls, holds and selects as
// the phone does. This adds what a system draws for an application: the menu for selected text and
// the magnifier.
function touches({api,surface,canvas,apple,labels,point,zoom,accept,copy,cut,paste,read,writable,shell,empty,all}){
    const down=new Set();
    let started=false, menu, glass;
    // A computer without a touch screen keeps its scroll bars. On a phone they never show before the
    // first finger scrolls.
    const start=()=>{if(!started){started=true;api.rg_touch_feel(+!apple);}};
    if(matchMedia('(pointer: coarse)').matches)start();
    // Or Safari selects the whole picture when a finger rests on it.
    Object.assign(canvas.style,{webkitUserSelect:'none',userSelect:'none',webkitTouchCallout:'none'});
    function pass(e,phase){
        start();
        if(phase===0)down.add(e.pointerId);
        else if(!down.has(e.pointerId))return;
        if(phase>1)down.delete(e.pointerId);
        accept(api.rg_touch((e.pointerId+1)>>>0,phase,...point(e),e.timeStamp));
    }
    const tell=phase=>accept(api.rg_touch(0,phase,0,0,0));
    function button(name,act,stay){
        const key=document.createElement('button');
        key.type='button';key.textContent=name;
        Object.assign(key.style,{font:'500 15px system-ui',color:'inherit',background:'none',border:'none',
            padding:'0 14px',minHeight:'44px',minWidth:'44px',cursor:'pointer'});
        // The field keeps the keyboard.
        key.addEventListener('pointerdown',e=>e.preventDefault());
        key.addEventListener('mousedown',e=>e.preventDefault());
        key.addEventListener('click',()=>{act();tell(stay?6:4);});
        menu.append(key);
    }
    function open(state){
        menu=document.createElement('div');
        menu.setAttribute('role','toolbar');
        menu.setAttribute('aria-label',labels.menu??'Selected text');
        const [red,green,blue]=canvas.getContext('2d').getImageData(0,0,1,1).data;
        const dark=red*.3+green*.6+blue*.1<128;
        Object.assign(menu.style,{position:'absolute',display:'flex',zIndex:'1',whiteSpace:'nowrap',
            colorScheme:dark?'dark':'light',background:'Canvas',color:'CanvasText',border:'1px solid GrayText',
            borderRadius:'12px',overflow:'hidden',boxShadow:'0 4px 16px rgb(0 0 0 / .3)',userSelect:'none'});
        const typed=state&4, some=state&8, board=writable;
        const [x,y,w,h]=[1,2,3,4].map(n=>api.rg_touch_info(n)), at=[x+w/2,y+h/2], edits=!shell(...at);
        if(typed&&some&&board&&edits)button(labels.cut??'Cut',cut);
        if(some&&board)button(labels.copy??'Copy',copy);
        if(typed&&read)button(labels.paste??'Paste',async()=>{
            try{const words=await read();if(words)paste(words);}
            catch(error){console.warn('Clipboard read refused',error);}
        });
        if(edits&&(some||!empty(...at)))button(labels.selectAll??'Select all',all,true);
        menu.state=state&12;
        surface.append(menu);
    }
    function close(){menu?.remove();menu=null;}
    /** After every frame. */
    function follow(){
        if(!started)return;
        const state=api.rg_touch_info(0), [zx,zy]=zoom();
        if(menu&&(!(state&1)||menu.state!==(state&12)))close();
        if(state&1){
            if(!menu)open(state);
            const [x,y,w,h]=[1,2,3,4].map(n=>api.rg_touch_info(n));
            const wide=menu.offsetWidth, tall=menu.offsetHeight, top=y*zy-tall-12;
            // Clear of the handles, and above when there is room.
            const at=top>=4?top:Math.min((y+h)*zy+30,surface.clientHeight-tall-4);
            const left=Math.max(4,Math.min((x+w/2)*zx-wide/2,surface.clientWidth-wide-4));
            Object.assign(menu.style,{left:left+'px',top:at+'px'});
        }
        magnify(state&2,zx,zy);
    }
    function magnify(on,zx,zy){
        if(!on){glass?.remove();glass=null;return;}
        const w=112, h=40, ratio=canvas.width/surface.clientWidth, near=1.25;
        if(!glass){
            glass=document.createElement('canvas');
            Object.assign(glass,{width:w*ratio,height:h*ratio});
            glass.setAttribute('aria-hidden','true');
            Object.assign(glass.style,{position:'absolute',width:w+'px',height:h+'px',borderRadius:h/2+'px',
                border:'1px solid GrayText',boxShadow:'0 4px 12px rgb(0 0 0 / .3)',pointerEvents:'none',zIndex:'1'});
            surface.append(glass);
        }
        const x=api.rg_touch_info(5)*zx, y=api.rg_touch_info(6)*zy;
        const from=[x-w/near/2,y-h/near/2,w/near,h/near].map(v=>v*ratio);
        glass.getContext('2d').drawImage(canvas,...from,0,0,glass.width,glass.height);
        const left=Math.max(4,Math.min(x-w/2,surface.clientWidth-w-4));
        Object.assign(glass.style,{left:left+'px',top:Math.max(4,y-h-36)+'px'});
    }
    // A page around may scroll under a finger, but not when it pulls a lever or carries something.
    // The browser asks when the finger comes down, right after `pass`, and at its first move.
    const keep=e=>{if(down.size&&e.cancelable&&api.rg_touch_info(0)&64)e.preventDefault();};
    return {pass,follow,keep,has:e=>down.has(e.pointerId),down:()=>down.size>0,typed:()=>!!(api.rg_touch_info(0)&16),
        clear:()=>{close();glass?.remove();}};
}
