// Read the same text people can browse without the runtime. Match every meaningful
// word, favouring type names and everyday aliases over the longer descriptions.
const split = text => text.toLowerCase().match(/[\p{L}\p{N}]+/gu) || [];
const common = new Set('a an the to that for something with of and i need want'.split(' '));

// One insertion, omission, substitution or adjacent transposition.
function close(a, b) {
    if (a.length < 4 || Math.abs(a.length - b.length) > 1) return false;
    let i = 0;
    while (i < a.length && a[i] === b[i]) i++;
    if (a.length !== b.length) return a.length < b.length
        ? a.slice(i) === b.slice(i + 1) : b.slice(i) === a.slice(i + 1);
    return a.slice(i + 1) === b.slice(i + 1) ||
        a[i] === b[i + 1] && a[i + 1] === b[i] && a.slice(i + 2) === b.slice(i + 2);
}

function index({name, words}) {
    const [aliases, description] = words.split('|');
    const names = name.replace(/([a-z])([A-Z])/g, '$1 $2');
    return [split(name), split(names), split(aliases), split(description || '')];
}

function match(fields, word) {
    let best = 0;
    fields.forEach((tokens, position) => {
        for (const token of tokens) {
            const score = token === word ? 20 : token.startsWith(word) ? 12 : close(word, token) ? 7 : 0;
            best = Math.max(best, score - position * 2);
        }
    });
    return best;
}

export function rank(items, query) {
    const tokens = [...new Set(split(query).filter(t => !common.has(t)))];
    if (!tokens.length) return items;
    const results = [];
    for (const item of items) {
        const fields = item.fields || index(item);
        let score = 0;
        for (const word of tokens) {
            const value = match(fields, word);
            if (!value) { score = 0; break; }
            score += value;
        }
        if (score) results.push({item, score});
    }
    return results.sort((a, b) => b.score - a.score).map(r => r.item);
}

const get = id => document.getElementById(id);
const choice = id => get(id)?.querySelector(':checked')?.value;
function browse() {
    const grid = document.querySelector('.tiles');
    const items = [...grid.children].map(link => {
        const item = {link, name: link.dataset.item, words: link.dataset.words};
        return {...item, fields: index(item)};
    });
    const url = new URL(location.href);
    const topics = [...get('topics').children];
    let topic = topics.find(b => b.textContent === url.searchParams.get('topic'))?.textContent;
    for (const button of topics) button.onclick = () => {
        topic = topic === button.textContent ? '' : button.textContent;
        update(true);
    };
    const filters = ['kind', 'size', 'touch', 'moving', 'data'];
    const flags = filters.slice(2);
    const ids = ['find', ...filters];
    const active = id => flags.includes(id) ? get(id).checked : choice(id) ?? get(id).value;
    for (const id of ids) {
        if (flags.includes(id)) get(id).checked = url.searchParams.has(id);
        else if (id === 'size') {
            const option = [...get(id).querySelectorAll('input')].find(input => input.value === url.searchParams.get(id));
            (option || get(id).querySelector('input')).checked = true;
        } else get(id).value = url.searchParams.get(id) || '';
    }
    function update(change) {
        for (const button of topics) button.setAttribute('aria-pressed', String(topic === button.textContent));
        const enabled = flags.filter(active);
        const visible = rank(items.filter(({link: {dataset: d}}) =>
            (!topic || d.topic === topic) &&
            (!active('kind') || d.kind === active('kind')) &&
            (!active('size') || d.size === 'all' || d.size === active('size')) &&
            enabled.every(flag => d.flags.split(' ').includes(flag))), active('find'));
        if (change || topic || ids.some(active)) {
            stop();
            grid.replaceChildren(...visible.map(item => item.link));
        }
        document.querySelector('output').textContent = visible.length
            ? visible.length + (visible.length === 1 ? ' widget' : ' widgets')
            : 'No matches. Try fewer words or clear the filters.';
        get('reset').hidden = !topic && !ids.some(active);
        const count = filters.filter(active).length;
        get('refine').textContent = count ? 'Filters (' + count + ')' : 'Filters';
        if (change) {
            for (const id of ids) {
                if (active(id)) url.searchParams.set(id, flags.includes(id) ? '1' : active(id));
                else url.searchParams.delete(id);
            }
            if (topic) url.searchParams.set('topic', topic);
            else url.searchParams.delete('topic');
            history.replaceState(null, '', url);
            if (grid.getBoundingClientRect().top < 0) window.scrollTo(0, 0);
        }
        firstPictures(grid);
    }
    for (const id of ids) get(id).addEventListener('input', () => update(true));
    get('reset').onclick = () => {
        topic = '';
        get('topics').scrollLeft = 0;
        for (const id of ids) {
            if (flags.includes(id)) get(id).checked = false;
            else if (id === 'size') get(id).querySelector('input').checked = true;
            else get(id).value = '';
        }
        update(true);
        get('find').focus();
    };
    get('refine').onclick = () => {
        const filters = get('filters');
        filters.hidden = !filters.hidden;
        get('refine').setAttribute('aria-expanded', String(!filters.hidden));
        if (!filters.hidden && filters.getBoundingClientRect().top < 0) window.scrollTo(0, 0);
    };
    document.addEventListener('rg:theme', stop);
    window.addEventListener('resize', () => {
        stop();
        const table = grid.querySelector('[data-item=Table] img');
        if (table) framePicture(table);
    });
    get('find').onkeydown = event => {
        if (event.key === 'Enter') grid.firstElementChild?.click();
    };
    update(false);

    // A tile stays a single link, even while it plays. Only one instance can
    // exist at a time. Moving across a row does not start a download.
    if (typeof WebAssembly === 'undefined') return;
    const playing = new IntersectionObserver(entries => {
        for (const entry of entries) {
            if (!entry.isIntersecting && entry.target.querySelector('.surface')) stop();
        }
    });
    for (const {link, name} of items) {
        let timer;
        link.addEventListener('pointerenter', event => {
            if (event.pointerType !== 'mouse' || navigator.connection?.saveData ||
                matchMedia('(prefers-reduced-motion: reduce)').matches) return;
            timer = setTimeout(() => {
                const box = link.querySelector('.picture');
                if (!link.matches(':hover') || box.getBoundingClientRect().bottom <= 0) return;
                playing.observe(link);
                play(box, name, true);
            }, 220);
        });
        link.addEventListener('pointerleave', () => { clearTimeout(timer); playing.unobserve(link); stop(); });
    }
}

let module, running, serial = 0;
const runtime = new URL('./rt/', import.meta.url);
function stop() {
    serial++;
    running?.destroy();
    running = null;
    document.querySelector('.surface')?.remove();
}
async function play(box, name, tile = false) {
    stop();
    const ticket = serial;
    const status = document.querySelector('output');
    if (!tile) status.textContent = 'Starting…';
    try {
        module ??= fetch(new URL('finder.wasm', runtime)).then(response => {
            if (!response.ok) throw Error(response.status);
            return response.arrayBuffer();
        }).then(bytes => WebAssembly.compile(bytes));
        const [{mount}, wasm] = await Promise.all([import('./rt/host.mjs'), module]);
        if (serial !== ticket || !box.isConnected || (tile && !box.matches(':hover'))) return;
        const surface = document.createElement('div');
        surface.className = 'surface';
        surface.inert = tile;
        if (tile) {
            // Lay out at the same logical size as the 2x picture. A short
            // grid cell would otherwise crop tall widgets as the pointer enters.
            const img = box.querySelector('[data-shot]');
            const width = img.naturalWidth / 2, height = img.naturalHeight / 2;
            if (!width || !height) return;
            const scale = img.getBoundingClientRect().width / width;
            surface.style.width = width + 'px';
            surface.style.height = height + 'px';
            surface.style.left = img.style.left;
            surface.style.top = img.style.top;
            surface.style.transform = 'scale(' + scale + ')';
        }
        surface.setAttribute('aria-label', document.querySelector('.finder h1').textContent + ' preview');
        surface.addEventListener('wheel', event => event.stopPropagation(), {capture:true, passive:true});
        box.append(surface);
        const route = [name, tile ? 'medium' : choice('scale'), choice('state') || 'live'].join('/');
        const app = await mount(surface, wasm, {
            route, dark: document.documentElement.dataset.mode === 'dark',
        });
        if (serial !== ticket) { app.destroy(); return; }
        running = app;
        if (!tile) status.textContent = 'Running';
    } catch {
        module = null;
        if (serial !== ticket) return;
        stop();
        if (!tile) status.textContent = 'Preview unavailable. Reset to retry.';
    }
}

function detail(box) {
    if (typeof WebAssembly === 'undefined') {
        document.querySelector('.choices').textContent = 'Static preview. Live examples require WebAssembly.';
        return;
    }
    let visible = false, paused = Boolean(navigator.connection?.saveData);
    function sync() {
        box.dataset.size = choice('scale');
        box.style.minHeight = box.dataset.height + 'px';
        get('pause').textContent = paused ? 'Run live' : 'Stop';
        if (visible && !paused) play(box, box.dataset.live);
        else { stop(); document.querySelector('output').textContent = 'Preview'; }
    }
    get('scale').onchange = sync;
    get('state')?.addEventListener('change', sync);
    get('restart').onclick = () => { paused = false; sync(); };
    get('pause').onclick = () => { paused = !paused; sync(); };
    document.addEventListener('rg:theme', sync);
    new IntersectionObserver(([entry]) => {
        visible = entry.isIntersecting;
        sync();
    }).observe(box);
}

// Frame the measured widget, with a little room for its shadow. Keep charts
// whole. For a tall calendar or table, start with the heading and first rows.
function framePicture(img) {
    const box = img.parentElement;
    if (!box.dataset.frame) return;
    const [x,y,w,h,width,height] = box.dataset.frame.split(' ').map(Number);
    const {kind, item} = box.parentElement.dataset;
    const whole = kind === 'Charts' || item === 'Companion';
    const table = item === 'Table' && box.clientWidth < 220;
    const aspect = 3 / 5; // Matches the tile aspect ratio.
    const view = table ? 196 : Math.max(160, w + 12, whole ? (h + 12) / aspect : 0);
    const left = table ? x - 6 : x + (w - view) / 2;
    const top = y + Math.min((h - view * aspect) / 2, -6);
    img.style.width = 100 * width / view + '%';
    img.style.height = 100 * height / (view * aspect) + '%';
    img.style.left = -100 * left / view + '%';
    img.style.top = -100 * top / (view * aspect) + '%';
    box.style.setProperty('--outline-w', Math.min(100, 100 * w / view) + '%');
    box.style.setProperty('--outline-h', Math.min(100, 100 * h / (view * aspect)) + '%');
}

function picture(img, visible) {
    if (!img.style.width || img.closest('[data-item=Table]')) framePicture(img);
    const src = img.dataset.shot + '-' + document.documentElement.dataset.mode + '.webp';
    img.setAttribute('fetchpriority', visible ? 'high' : 'low');
    if (img.getAttribute('src') === src) return;
    img.classList.remove('ready');
    // The load event can precede rasterization by several frames on a phone.
    // Keep the outline until these pixels can be painted, even on a theme flip.
    img.decoding = visible ? 'sync' : 'async';
    img.src = src;
    img.decode().then(() => {
        if (img.getAttribute('src') === src) img.classList.add('ready');
    }).catch(() => {
        // A new source cancels the previous decode. Keep the outline on failure.
    });
}

// Request the first rows synchronously, including when returning to a search.
// WebKit can eagerly fetch an entire catalog of lazy dark-mode picture sources.
function firstPictures(grid) {
    for (const tile of grid.children) {
        const img = tile.querySelector('[data-shot]');
        const rect = img.parentElement.getBoundingClientRect();
        if (rect.top >= innerHeight * 2) break;
        if (rect.bottom > 0) picture(img, rect.top < innerHeight);
    }
}

if (typeof document !== 'undefined') {
    const grid = document.querySelector('.tiles');
    const images = document.querySelectorAll('[data-shot]');
    if (grid) browse();
    else {
        picture(images[0], true);
        detail(document.querySelector('[data-live]'));
    }
    const near = new Set();
    const observer = new IntersectionObserver(entries => {
        for (const {target, isIntersecting, boundingClientRect: rect} of entries) {
            if (isIntersecting) {
                near.add(target);
                picture(target, rect.top < innerHeight && rect.bottom > 0);
            } else near.delete(target);
        }
    }, {rootMargin: innerHeight + 'px 0px'});
    for (const img of images) observer.observe(img);
    document.addEventListener('rg:theme', () => {
        for (const img of near) picture(img, img.getBoundingClientRect().top < innerHeight);
    });
}
