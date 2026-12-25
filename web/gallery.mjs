import { mount } from './host.mjs';
const root = document.getElementById('gallery');
const query = new URLSearchParams(location.search);
// The Rust gallery owns the valid routes. Bound untrusted query strings
// before handing them to the portable ABI's 1 KiB route buffer.
const section = query.get('section') ?? '';
try {
    const host = await mount(root, new URL('./portable.wasm',import.meta.url), {
        back:true,
        route:/^[a-z0-9_-]{1,1024}$/.test(section) ? section : '',
        dark:query.has('dark') || (!query.has('light') && matchMedia('(prefers-color-scheme: dark)').matches)
    });
    root.dataset.ready = 'true';
    root.addEventListener('rg:dispose',host.destroy,{once:true});
} catch(error) {
    root.querySelector('[role=status]')?.firstChild.replaceWith('Unable to load the gallery. ');
    console.error(error);
}
