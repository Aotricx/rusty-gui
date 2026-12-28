// Runs the gallery inside a page. Every demo is a separate WebAssembly instance of the same
// Rust application that the desktop, iOS and Android hosts run. A guide loads the part of it that
// holds its section, which is about half of the whole, and each part is compiled once.
const root = document.documentElement;
const runtime = new URL('./rt/', import.meta.url);
const coarse = matchMedia('(pointer: coarse)');
const binaries = new Map();
let host;

function compiled(part) {
    const url = new URL(part ? `gallery-${part}.wasm` : 'portable.wasm', runtime);
    const load = async () => {
        const response = await fetch(url, { credentials: 'same-origin' });
        if (!response.ok) throw Error('WASM load failed: ' + response.status);
        return response;
    };
    if (!binaries.has(part)) binaries.set(part, WebAssembly.compileStreaming(load())
        // A server that sends another content type still works, just without streaming.
        .catch(async () => WebAssembly.compile(await (await load()).arrayBuffer()))
        // A failure is not kept, so starting a demo again retries.
        .catch(error => { binaries.delete(part); throw error; }));
    return binaries.get(part);
}

// On a phone a demo is as high as what it shows, so that the page is all that scrolls.
const phone = matchMedia('(max-width: 640px)');

async function launch(box, section, part, label, inline = true) {
    // An app has parts that scroll by themselves, so it keeps its frame.
    const fit = inline && phone.matches && !['booking', 'film'].includes(section);
    // Without a part it is the gallery with its tabs, for which it needs all sections.
    host ??= import(new URL('host.mjs', runtime));
    const [{ mount }, module] = await Promise.all([host, compiled(part)]);
    const surface = document.createElement('div');
    surface.className = 'demo__app';
    surface.setAttribute('aria-label', label);
    box.append(surface);
    try {
        const app = await mount(surface, module, {
            route: `${fit ? 'fit/' : part ? 'inline/' : ''}${section}@${root.dataset.preset}`,
            dark: root.dataset.mode === 'dark',
            fit,
        });
        // The page scrolls past an inline demo until the reader has clicked or tabbed into it.
        if (inline) surface.addEventListener('wheel', event => {
            if (!surface.contains(document.activeElement)) event.stopPropagation();
        }, { capture: true, passive: true });
        return { surface, fit, stop() { app.destroy(); surface.remove(); } };
    } catch (error) {
        surface.remove();
        throw error;
    }
}

function demo(figure) {
    const frame = figure.querySelector('.demo__frame');
    const status = figure.querySelector('[data-demo-status]');
    const toggle = figure.querySelector('[data-demo-toggle]');
    const guard = figure.querySelector('[data-demo-guard]');
    // The home page shows the gallery itself, on a phone without its tabs.
    const whole = figure.classList.contains('demo--xl');
    const label = `${figure.querySelector('.demo__title').textContent}, a running rusty-gui application`;
    let running, starting = false, again = false, wanted = false, held = false, visible = false, engaged = false;

    function show(state, text) {
        figure.classList.toggle('is-live', state === 'live');
        figure.classList.toggle('is-failed', state === 'failed');
        status.textContent = text;
        toggle.textContent = state === 'live' || state === 'loading' ? 'Stop' : 'Run live';
        figure.classList.toggle('is-fit', Boolean(running?.fit));
        guard.hidden = !(state === 'live' && coarse.matches && !engaged && !running?.fit);
    }
    async function start() {
        // The theme changed while the application was starting: start it once more afterwards.
        if (starting) { again = true; return; }
        starting = true;
        if (!running) show('loading', 'Starting');
        try {
            const next = await launch(frame, figure.dataset.route, whole && !phone.matches ? '' : figure.dataset.part, label);
            running?.stop();
            running = next;
            if (wanted) show('live', 'Live');
            else stop();
        } catch (error) {
            console.error(error);
            wanted = false;
            show('failed', 'Could not start');
        }
        starting = false;
        if (again) {
            again = false;
            if (running) start();
        }
    }
    function stop() {
        // The page must not jump when the picture takes the place of the application.
        frame.style.minHeight = running?.fit ? `${frame.offsetHeight}px` : '';
        running?.stop();
        running = undefined;
        show('idle', 'Preview');
    }
    function sync() {
        wanted = visible && !held;
        if (wanted && !running) start();
        else if (!wanted && running && !starting) stop();
    }

    guard.addEventListener('click', () => {
        engaged = true;
        guard.hidden = true;
        running?.surface.querySelector('canvas')?.focus({ preventScroll: true });
    });
    toggle.hidden = false;
    toggle.addEventListener('click', () => {
        held = Boolean(running) || starting;
        visible = true;
        sync();
    });
    // A demo that is far from the window is stopped, so it cannot keep animating unseen.
    new IntersectionObserver(([entry]) => {
        visible = entry.isIntersecting;
        if (!visible) engaged = false;
        sync();
    }, { rootMargin: '60% 0px' }).observe(figure);
    document.addEventListener('rg:theme', () => { if (running || starting) start(); });
    phone.addEventListener('change', () => {
        frame.style.minHeight = '';
        if (running || starting) start();
    });
    coarse.addEventListener('change', () => { if (running) show('live', 'Live'); });
    // Readers who asked for less data start a demo themselves.
    held = Boolean(navigator.connection?.saveData);
    show('idle', 'Preview');
}

for (const figure of document.querySelectorAll('[data-demo]')) demo(figure);

// The gallery page: one application that fills the window.
const stage = document.querySelector('[data-gallery]');
if (stage) {
    const sections = stage.dataset.gallery.split(' ');
    const asked = new URLSearchParams(location.search).get('section');
    const section = sections.includes(asked) ? asked : sections[0];
    let running, starting = false, again = false;
    async function start() {
        if (starting) { again = true; return; }
        starting = true;
        try {
            const focused = running?.surface.contains(document.activeElement);
            const next = await launch(stage, section, '', 'rusty-gui gallery', false);
            running?.stop();
            running = next;
            stage.dataset.ready = 'true';
            stage.querySelector('[role=status]').hidden = true;
            // A theme change replaces the application. Keep the keyboard where it was.
            if (focused) running.surface.querySelector('canvas')?.focus({ preventScroll: true });
        } catch (error) {
            console.error(error);
            stage.querySelector('[role=status]').textContent = 'The gallery could not start in this browser.';
        }
        starting = false;
        if (again) { again = false; start(); }
    }
    document.addEventListener('rg:theme', start);
    start();
}
