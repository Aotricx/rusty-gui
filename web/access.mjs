// Keep live DOM identities across paints so assistive focus survives updates.
const roles = {StaticText:'', TextBox:'textbox',MultilineTextBox:'textbox',SearchBox:'searchbox',
    ListBoxOption:'option',ScrollArea:'group',Terminal:'log',Image:'img',Document:'document'};
// `trusted` rejects synthetic events when the mount asks for trusted input only. `say` receives what
// a screen reader has to hear without going there: news, and whether it may interrupt.
export function accessibility(tree,send,trusted=()=>true,say=()=>{}) {
    const live = new Map();
    // What each live node said last. What stands there from the start is no news.
    let news;
    function attr(el,name,value) {
        if(value==null) { if(el.hasAttribute(name))el.removeAttribute(name); }
        else if(el.getAttribute(name)!==String(value))el.setAttribute(name,value);
    }
    return function sync(nodes) {
        const keep = new Set();
        const ordered = [], said = new Map(), fresh = new Map();
        for (const n of nodes) {
            keep.add(n.id);
            let el=live.get(n.id);
            if(!el){
                el=document.createElement('div');
                live.set(n.id,el);
                el.addEventListener('click',event=>{if(trusted(event))send(16,0,0,n.id);});
                el.addEventListener('focus',event=>{if(trusted(event))send(21,0,0,n.id);});
                el.addEventListener('keydown',event=>{
                    if(trusted(event)&&(event.key==='Enter'||event.key===' ')) {
                        event.preventDefault();event.stopPropagation();send(16,0,0,n.id);
                    }
                });
            }
            ordered.push(el);
            const heading=n.role.startsWith('Heading');
            const role=heading?'heading':roles[n.role]??n.role.toLowerCase();
            attr(el,'role',role||null);
            attr(el,'aria-level',heading?n.role.match(/\d+/)?.[0]:null);
            attr(el,'aria-label',n.label);
            attr(el,'aria-description',n.description);
            attr(el,'aria-disabled',n.disabled||null);
            const ranged=role==='slider'||role==='progressbar';
            attr(el,'aria-valuenow',ranged?n.now??(parseFloat(n.value)||0):null);
            attr(el,'aria-valuemin',ranged?n.min:null);
            attr(el,'aria-valuemax',ranged?n.max:null);
            attr(el,'aria-valuetext',ranged&&n.value&&n.value!==String(n.now)?n.value:null);
            attr(el,'aria-roledescription',n.kind);
            if(n.live){
                const words=n.news;
                said.set(n.id,words);
                if(news&&words&&news.get(n.id)!==words)
                    fresh.set(n.live,[...fresh.get(n.live)??[],words]);
            }
            // Browsers read only new text of a live node, not a new name, so `say` does it. Terminal
            // text is replaced whole, so a live log would read the screen again.
            attr(el,'aria-live',n.live||n.role==='Terminal'?'off':null);
            attr(el,'aria-multiline',n.role==='MultilineTextBox'||null);
            attr(el,'tabindex',n.interactive&&!n.disabled?-1:null);
            // A button cannot be selected on the web, such as a day of a calendar. It is pressed.
            if(role==='button')n.pressed??=n.selected;
            for (const prop of ['checked','selected','expanded','pressed']) attr(el,'aria-'+prop,n[prop]);
            const text = n.value||(!role||heading?n.label:'');
            if(el.textContent!==text)el.textContent=text;
            const box=[n.x,n.y,n.w,n.h].join(',');
            if(el.dataset.box!==box){
                el.dataset.box=box;
                Object.assign(el.style,{left:n.x+'px',top:n.y+'px',width:n.w+'px',height:n.h+'px'});
            }
        }
        news=said;
        for (const [how,words] of fresh) say(words.join('. '),how);
        for (const [id,el] of live) if(!keep.has(id)) { el.remove();live.delete(id); }
        // Reading order follows the snapshot, also after an insertion in the middle.
        const focused=document.activeElement;
        let at=tree.firstChild;
        for (const el of ordered) {
            if(el===at)at=el.nextSibling;
            else tree.insertBefore(el,at);
        }
        // Moving a focused node blurs it.
        if(ordered.includes(focused)&&document.activeElement!==focused)focused.focus({preventScroll:true});
    };
}
