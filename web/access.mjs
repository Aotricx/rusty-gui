// Keep live DOM identities across paints so assistive focus survives updates.
const roles = {StaticText:'', TextBox:'textbox',MultilineTextBox:'textbox',SearchBox:'searchbox',
    ListBoxOption:'option',ScrollArea:'group',Terminal:'log',Image:'img',Document:'document'};
export function accessibility(tree,send) {
    const live = new Map();
    function attr(el,name,value) {
        if(value==null) { if(el.hasAttribute(name))el.removeAttribute(name); }
        else if(el.getAttribute(name)!==String(value))el.setAttribute(name,value);
    }
    return function sync(nodes) {
        const keep = new Set();
        for (const n of nodes) {
            keep.add(n.id);
            let el=live.get(n.id);
            if(!el){
                el=document.createElement('div');
                live.set(n.id,el);tree.append(el);
                el.addEventListener('click',()=>send(16,0,0,n.id));
                el.addEventListener('focus',()=>send(21,0,0,n.id));
                el.addEventListener('keydown',event=>{
                    if(event.key==='Enter'||event.key===' ') {
                        event.preventDefault();event.stopPropagation();send(16,0,0,n.id);
                    }
                });
            }
            const heading=n.role.startsWith('Heading');
            const role=heading?'heading':roles[n.role]??n.role.toLowerCase();
            attr(el,'role',role||null);
            attr(el,'aria-level',heading?n.role.match(/\d+/)?.[0]:null);
            attr(el,'aria-label',n.label);
            attr(el,'aria-description',n.description);
            attr(el,'aria-disabled',n.disabled||null);
            attr(el,'aria-valuenow',role==='slider'||role==='progressbar'?parseFloat(n.value)||0:null);
            attr(el,'aria-multiline',n.role==='MultilineTextBox'||null);
            attr(el,'tabindex',n.interactive&&!n.disabled?-1:null);
            for (const prop of ['checked','selected','expanded','pressed']) attr(el,'aria-'+prop,n[prop]);
            const text = n.value||(!role||heading?n.label:'');
            if(el.textContent!==text)el.textContent=text;
            const box=[n.x,n.y,n.w,n.h].join(',');
            if(el.dataset.box!==box){
                el.dataset.box=box;
                Object.assign(el.style,{left:n.x+'px',top:n.y+'px',width:n.w+'px',height:n.h+'px'});
            }
        }
        for (const [id,el] of live) if(!keep.has(id)) { el.remove();live.delete(id); }
    };
}
