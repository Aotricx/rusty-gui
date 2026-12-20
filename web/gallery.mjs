import { mount } from './host.mjs';
const root = document.getElementById('gallery');
const query = new URLSearchParams(location.search);
const pages = ['themes','controls','surfaces','data','overlays','composers','files','calendar','email','runs'];
try {
    const host = await mount(root, new URL('./portable.wasm',import.meta.url), {
        route:pages.includes(query.get('section')) ? query.get('section') : 'controls',
        dark:query.has('dark') || (!query.has('light') && matchMedia('(prefers-color-scheme: dark)').matches)
    });
    root.dataset.ready = 'true';
    root.addEventListener('rg:dispose',host.destroy,{once:true});
} catch(error) {
    root.querySelector('[role=status]')?.firstChild.replaceWith('Unable to load the gallery. ');
    console.error(error);
}
