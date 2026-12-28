// The application as a screen reader and other help of the system find it: an element for each
// control and text, in the same place and order, inside of what it belongs to. Elements stay the same
// across paints, so that whoever stands on one keeps standing there.
const roles={StaticText:null,TextBox:'textbox',MultilineTextBox:'textbox',SearchBox:'searchbox',ListBoxOption:'option',
    ScrollArea:'group',Terminal:'log',Image:'img',Document:'document',AlertDialog:'alertdialog'};
// What may hold others. In everything else a browser hides what is inside of it.
const holders=/^(Group|RadioGroup|List|ListBox|ListItem|Menu|MenuBar|TabList|TabPanel|Dialog|AlertDialog|Table|Row|Cell|Tree|Toolbar|ScrollArea|Document|Status|Alert)$/;
// These mean something only inside of the other. A browser drops one that stands alone.
const homes={ListItem:['List'],ListBoxOption:['ListBox'],MenuItem:['Menu','MenuBar'],TreeItem:['Tree'],Row:['Table'],
    Cell:['Row'],ColumnHeader:['Row']};
const states=['checked','selected','expanded','pressed'];
// Which of them each role may have.
const fitting={checkbox:['checked'],switch:['checked'],radio:['checked'],menuitem:['expanded'],option:['selected','checked'],
    tab:['selected'],row:['selected','expanded'],cell:['selected'],treeitem:['selected','expanded','checked'],
    button:['pressed','expanded'],combobox:['expanded'],link:['expanded']};
const field=/^(TextBox|MultilineTextBox|SearchBox)$/;
export {field};

// `trusted` rejects synthetic events when the mount asks for trusted input only. `say` receives what
// a screen reader has to hear without going there: news, and whether it may interrupt. `met` is called
// when a screen reader acts here. Nobody else can: the elements take no pointer.
export function accessibility(tree,send,trusted=()=>true,say=()=>{},met=()=>{}) {
    const live=new Map(), views=new Map();
    // What each live node said last. What stands there from the start is no news.
    let news, moving=false;
    function attr(el,name,value) {
        if(value==null) { if(el.hasAttribute(name))el.removeAttribute(name); }
        else if(el.getAttribute(name)!==String(value))el.setAttribute(name,value);
    }
    function place(el,x,y,w,h) {
        const box=[x,y,w,h].join(',');
        if(el.dataset.box===box)return;
        el.dataset.box=box;
        Object.assign(el.style,{left:x+'px',top:y+'px',width:w+'px',height:h+'px'});
    }
    function make(n) {
        const el=document.createElement('div');
        const act=(event,kind)=>{
            if(!trusted(event)||event.target!==el)return;
            met();send(kind,0,0,n.id);
        };
        el.addEventListener('click',event=>act(event,16));
        // Only what the page itself did not move here.
        el.addEventListener('focus',event=>{if(!moving)act(event,21);});
        el.addEventListener('keydown',event=>{
            if(event.target!==el||!trusted(event)||event.shiftKey||event.ctrlKey||event.altKey||event.metaKey)return;
            // A swipe up or down on a slider arrives as an arrow key.
            const slide=el.getAttribute('role')==='slider'&&{ArrowUp:26,ArrowRight:26,ArrowDown:27,ArrowLeft:27}[event.key];
            if(slide)act(event,slide);
            // The application has the keyboard elsewhere, but the person stands here.
            else if((event.key==='Enter'||event.key===' ')&&sync.focused!==n.id)act(event,16);
            else return;
            event.preventDefault();event.stopPropagation();
        });
        return el;
    }
    // An area that scrolls. A screen reader that goes on past its edge asks the browser to scroll
    // there, and the application does it instead.
    function area(key,[x,y,w,h]) {
        let el=views.get(key);
        if(!el){
            el=document.createElement('div');
            // Keeps room below, so that the area can stand at its beginning.
            el.floor=document.createElement('div');
            el.floor.dataset.stays=1;
            Object.assign(el.floor.style,{position:'absolute',width:'1px',height:'1px'});
            el.append(el.floor);
            views.set(key,el);
            el.addEventListener('scroll',()=>{
                const dx=el.scrollLeft-el.base[0], dy=el.scrollTop-el.base[1];
                if(Math.hypot(dx,dy)<1)return;
                rest(el);met();
                const [x,y,w,h]=el.view;
                for(const [kind,a,b] of [[5,0,0],[4,dx,dy],[6,0,0]])send(kind,x+w/2,y+h/2,a,b);
            });
        }
        el.view=[x,y,w,h];
        return el;
    }
    function rest(el){[el.scrollLeft,el.scrollTop]=el.base;}
    /** Puts `list` into `el` in this order, in place of what it had, which may be only words. */
    function fill(el,list) {
        const past=at=>{while(at?.dataset?.stays)at=at.nextSibling;return at;};
        let at=past(el.firstChild);
        for(const child of list) {
            if(child===at)at=past(child.nextSibling);
            else el.insertBefore(child,at);
        }
        while(at){const next=at.nextSibling;if(!at.dataset?.stays)at.remove();at=next;}
    }
    function sync(nodes) {
        const rows=new Map(), top={el:tree,x:0,y:0,parts:[]};
        const said=new Map(), fresh=new Map(), used=new Set();
        const full=new Set(nodes.map(n=>n.in)), rowed=nodes.some(n=>n.role==='Row');
        const inside=(row,homes)=>{
            let up=row.up;
            while(up?.n&&/^(Group|ScrollArea)$/.test(up.n.role))up=up.up;
            return homes.includes(up?.n?.role);
        };
        for(const n of nodes) {
            const up=rows.get(n.in);
            if(n.live){
                said.set(n.id,n.news);
                if(news&&n.news&&news.get(n.id)!==n.news)fresh.set(n.live,[...fresh.get(n.live)??[],n.news]);
            }
            if(n.printed!=null) {
                // What a program wrote since the last time, below what the person typed.
                said.set(n.id,n.printed);
                const more=n.printed-(news?.get(n.id)??n.printed);
                if(more>0)fresh.set('polite',[...fresh.get('polite')??[],n.news.split('\n').slice(-more).join('\n')]);
            }
            // What only repeats the control it is in, and frames that say nothing.
            const holds=holders.test(n.role)||(full.has(n.id)&&/^(StaticText|Heading)/.test(n.role)&&!n.interactive&&!n.hush);
            const plain=n.hush&&(!holds||/^(Group|ScrollArea)$/.test(n.role)||!full.has(n.id));
            if(plain||(!n.label&&!n.value&&!n.interactive&&/^(Group|StaticText|Separator|Image|ScrollArea)$/.test(n.role))){
                rows.set(n.id,up);
                continue;
            }
            let holder=up??top;
            while(holder!==top&&!holder.holds)holder=holder.up;
            const row={n,holds,up:holder,parts:[],x:n.x,y:n.y};
            // What is one button for the browser holds nothing either.
            row.alone=homes[n.role]&&!inside(row,homes[n.role]);
            if(n.interactive&&(row.alone||n.role==='ListItem'))row.holds=false;
            rows.set(n.id,row);
            holder.parts.push(row);
        }
        function describe(row,el) {
            const n=row.n, alone=row.alone, heading=n.role.startsWith('Heading');
            const bare=n.role==='Table'&&!rowed;
            // Of a row that is one button, or stands alone, only its being a button matters.
            let role=heading?'heading':roles[n.role]===undefined?n.role.toLowerCase():roles[n.role];
            if(alone||bare)role=n.interactive?'button':row.parts.length?'group':null;
            else if(n.role==='ListItem'&&n.interactive)role='button';
            attr(el,'role',role);
            // A group is passed over on a phone, so what a card shows stands in it as text.
            if(/^(Group|ScrollArea)$/.test(n.role)&&n.label&&row.parts.length&&!n.value&&!n.description&&!alone){role=null;attr(el,'role',null);}
            const words=n.value||(!role||heading?n.label:'');
            // Text is its own name. Named again it would be read twice.
            const own=n.role==='Document'&&n.value?.trimStart().startsWith(n.label);
            // A group with words of its own is passed over on a phone, so they stand in it as text.
            const renamed=n.value&&n.value!==n.label;
            const page=n.role==='Document';
            row.told=row.parts.length&&(page||(!role||heading)&&!renamed)?words:'';
            attr(el,'aria-label',own||row.told&&!page?null:(role&&!heading)||renamed||row.parts.length?n.label||null:null);
            if(!role&&!heading&&el.hasAttribute('aria-label'))attr(el,'role','group');
            attr(el,'aria-level',heading?n.role.match(/\d+/)?.[0]:role==='treeitem'?n.level:null);
            const counted=/^(treeitem|option|listitem|menuitem|tab|radio)$/.test(role??'')&&n.place;
            attr(el,'aria-posinset',counted?n.place[0]:null);
            attr(el,'aria-setsize',counted?n.place[1]:null);
            attr(el,'aria-rowindex',role==='row'&&n.place?n.place[0]:null);
            // What holds others shows them, not its value, such as how much a picture is enlarged.
            const beside=row.parts.length&&role&&!heading&&role!=='document'&&renamed;
            attr(el,'aria-description',n.description||(beside?n.value:null));
            attr(el,'aria-keyshortcuts',n.keys);
            attr(el,'aria-placeholder',field.test(n.role)?n.hint:null);
            attr(el,'aria-disabled',n.disabled||null);
            attr(el,'aria-readonly',n.readonly&&field.test(n.role)||null);
            attr(el,'aria-required',n.required);
            attr(el,'aria-invalid',n.invalid);
            attr(el,'aria-sort',role==='columnheader'?n.sort:null);
            attr(el,'aria-modal',/dialog$/.test(role??'')||null);
            const ranged=role==='slider'||role==='progressbar';
            attr(el,'aria-valuenow',ranged?n.now:null);
            attr(el,'aria-valuemin',ranged?n.min:null);
            attr(el,'aria-valuemax',ranged?n.max:null);
            attr(el,'aria-valuetext',ranged&&n.value&&n.value!==String(n.now)?n.value:null);
            attr(el,'aria-roledescription',role?n.kind:null);
            // Browsers read only new text of a live node, not a new name, so `say` does it. Terminal
            // text is replaced whole, so a live log would read the screen again.
            attr(el,'aria-live',n.live||n.role==='Terminal'?'off':null);
            attr(el,'aria-multiline',n.role==='MultilineTextBox'||null);
            attr(el,'aria-haspopup',role==='combobox'?'listbox':null);
            // A screen reader acts on a field with a press. Only standing on it must not open a keyboard.
            attr(el,'tabindex',n.interactive&&!n.disabled&&!field.test(n.role)?-1:null);
            const can=fitting[role]??[], has={...n};
            // A button cannot be selected on the web, such as a day of a calendar. It is pressed.
            if(role==='button')has.pressed??=n.selected??n.checked;
            if(role==='combobox')has.expanded??=false;
            if(role==='menuitem'&&n.checked!=null){attr(el,'role','menuitemcheckbox');can.includes('checked')||(has.shown=true);}
            for(const prop of states)attr(el,'aria-'+prop,can.includes(prop)||(prop==='checked'&&has.shown)?has[prop]:null);
            if(!row.parts.length&&el.textContent!==words)el.textContent=words;
        }
        /** Where `label` stands in `words`: as whole words if it does anywhere, so not `here` in `there`. */
        function spot(words,label) {
            const part=/[\p{L}\p{N}_]/u;
            let at=words.indexOf(label), first=at;
            for(;at>=0;at=words.indexOf(label,at+1)) {
                const joins=(a,b)=>part.test(a??'')&&part.test(b??'');
                if(!joins(words[at-1],label[0])&&!joins(label.at(-1),words[at+label.length]))return at;
            }
            return first;
        }
        /** The words of a text around the links and controls in it, each in its place. `top` and `left`
         *  are where its words lie in a view that is scrolled. */
        function woven(row,list,top=0,left=0) {
            const pieces=row.el.pieces??=[], out=[], others=[];
            const tell=words=>{
                if(!words.trim())return;
                // Apart from each other, or Safari joins the words before a link and those after it.
                const piece=pieces[count]??=document.createElement('div');
                count++;
                Object.assign(piece.style,{left:left+'px',top:top+'px',width:'100%',height:'100%'});
                if(piece.textContent!==words)piece.textContent=words;
                out.push(piece);
            };
            let rest=row.told, count=0;
            for(const el of list) {
                const n=row.parts.find(part=>part.el===el)?.n;
                // The button of a sample is beside the words, though they may say `Copy` too.
                const label=row.n.role!=='Document'||/^(Link|Checkbox)$/.test(n?.role)?n?.label:null;
                const at=label?spot(rest,label):-1;
                // A finger finds it before the words, which take the whole place.
                el.style.zIndex=1;
                if(at<0){others.push(el);continue;}
                // A check box says its state, so the marks before it are not read.
                const before=rest.slice(0,at);
                tell(n.role==='Checkbox'?before.replace(/(^|\n)[^\S\n]*(?:(?:[-*+]|\d+[.)])[^\S\n]+)?\[[ xX]\]\s*$/,'$1'):before);
                out.push(el);
                rest=rest.slice(at+label.length);
            }
            tell(rest);
            return [...out,...others];
        }
        function build(row) {
            const list=[], areas=new Map();
            for(const part of row.parts) {
                const n=part.n, view=n.view, key=view&&String(view);
                let el=live.get(n.id);
                if(!el)live.set(n.id,el=make(n));
                part.el=el;
                let home=row, into=list;
                if(view&&key!==row.view) {
                    let there=areas.get(key);
                    if(!there) {
                        const id=(row.n?.id??0)+' '+areas.size;
                        used.add(id);
                        there={el:area(id,view),x:view[0],y:view[1],list:[],above:0,before:0};
                        areas.set(key,there);
                        list.push(there.el);
                        place(there.el,view[0]-row.x,view[1]-row.y,view[2],view[3]);
                        there.el.style.overflow='hidden';
                    }
                    home=there;into=there.list;
                    there.above=Math.max(there.above,view[1]-n.y);
                    there.before=Math.max(there.before,view[0]-n.x);
                }
                part.view=key;part.home=home;
                into.push(el);
            }
            for(const part of row.parts) {
                const {n,el,home}=part;
                place(el,n.x-home.x+(home.before??0),n.y-home.y+(home.above??0),n.w,n.h);
                describe(part,el);
                build(part);
            }
            // The links of a page are in a view of their own, and its words belong around them.
            const around=row.told&&[...areas.values()].find(there=>there.list.some(el=>/^(link|checkbox)$/.test(el.getAttribute('role'))));
            for(const there of areas.values()) {
                fill(there.el,there===around?woven(row,there.list,there.above,there.before):there.list);
                const [,,w,h]=there.el.view;
                Object.assign(there.el.floor.style,{left:there.before+w-1+'px',top:there.above+h-1+'px'});
                there.el.base=[there.before,there.above];
            }
            // A text has words in it, not elements.
            if(row.parts.length||row.el.firstElementChild||row===top)fill(row.el,row.told&&!around?woven(row,list):list);
        }
        const before=document.activeElement;
        build(top);
        // A detached view ignores scrollTop. Place the whole tree first so a
        // reader returning to a list starts on the row the application shows.
        for(const id of used)rest(views.get(id));
        news=said;
        for(const [how,words] of fresh)say(words.join('. '),how);
        const kept=new Set([...rows.values()].map(row=>row?.n?.id));
        for(const id of live.keys())if(!kept.has(id)){live.get(id).remove();live.delete(id);}
        for(const id of views.keys())if(!used.has(id)){views.get(id).remove();views.delete(id);}
        // Moving a focused node blurs it.
        if(before!==document.activeElement&&tree.contains(before))move(before);
    }
    function move(el) {
        moving=true;
        try{el.focus({preventScroll:true});}finally{moving=false;}
    }
    sync.element=id=>live.get(id);
    sync.move=move;
    return sync;
}
