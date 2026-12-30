// Runs the gallery inside a page. Every demo is a separate WebAssembly instance of the same
// Rust application that the desktop, iOS and Android hosts run. A guide loads the part of it that
// holds its section, and each part is compiled once.
const root = document.documentElement;
const runtime = new URL('./rt/', import.meta.url);
const coarse = matchMedia('(pointer: coarse)');
const binaries = new Map();
let host;

function compiled(part, priority = 'auto') {
    if (binaries.has(part)) return binaries.get(part).promise;
    const controller = new AbortController();
    const url = new URL(`gallery-${part}.wasm`, runtime);
    const load = async () => {
        const response = await fetch(url, { signal: controller.signal, priority });
        if (!response.ok) throw Error('WASM load failed: ' + response.status);
        // A host without the WASM content type still needs only one request.
        if (WebAssembly.compileStreaming && response.headers.get('Content-Type')?.split(';')[0] === 'application/wasm')
            return WebAssembly.compileStreaming(response);
        return WebAssembly.compile(await response.arrayBuffer());
    };
    const promise = load().catch(error => {
        if (binaries.get(part)?.promise === promise) binaries.delete(part);
        throw error;
    });
    binaries.set(part, { promise, controller });
    return promise;
}

// On a phone a demo is as high as what it shows, so that the page is all that scrolls.
const phone = matchMedia('(max-width: 640px)');

async function launch(box, section, part, label, onActivity) {
    const inline = !onActivity;
    // An app has parts that scroll by themselves, so it keeps its frame.
    const fit = inline && phone.matches && !['booking', 'film'].includes(section);
    host ??= import(new URL('host.mjs', runtime));
    const [{ mount }, module] = await Promise.all([host, compiled(part)]);
    const surface = document.createElement('div');
    surface.className = 'demo__app';
    surface.setAttribute('aria-label', label);
    box?.append(surface);
    try {
        const app = await mount(surface, module, {
            route: `${fit ? 'fit/' : inline ? 'inline/' : ''}${section}@${root.dataset.preset}`,
            dark: root.dataset.mode === 'dark',
            fit, onActivity,
        });
        // The page scrolls past an inline demo until the reader has clicked or tabbed into it.
        if (box) surface.addEventListener('wheel', event => {
            if (!surface.contains(document.activeElement)) event.stopPropagation();
        }, { capture: true, passive: true });
        return { surface, fit, park: app.park, resume: app.resume, stop() { app.destroy(); surface.remove(); } };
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
            const next = whole && !phone.matches
                ? gallery(frame, figure.dataset.routes, label, figure.dataset.route)
                : await launch(frame, figure.dataset.route, figure.dataset.part, label);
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
    document.addEventListener('rg:theme', () => {
        if (running?.theme) running.theme();
        else if (running || starting) start();
    });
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

// One visible application. Keep the other instances off the page, so returning
// to a sample preserves edits without adding another tree for a screen reader.
function gallery(box, manifest, label, embedded) {
    const routes = new Map(manifest.split(' ').map(pair => pair.split(':')));
    const sections = [...routes.keys()];
    const address = () => {
        const id = new URLSearchParams(location.search).get('section');
        return routes.has(id) ? id : sections[0];
    };
    const surface = document.createElement('div');
    surface.className = 'demo__app gallery-host';
    if (embedded) surface.addEventListener('wheel', event => {
        if (!surface.contains(document.activeElement)) event.stopPropagation();
    }, { capture: true, passive: true });
    const notice = document.createElement('div');
    notice.className = 'gallery-notice';
    const status = document.createElement('span');
    status.setAttribute('role', 'status');
    const retry = document.createElement('button');
    retry.className = 'demo__action';
    retry.textContent = 'Retry';
    notice.append(status, retry);
    surface.append(notice);
    if (!embedded) box.querySelector('[role=status]').hidden = true;
    box.append(surface);

    const apps = new Map();
    let current, choices, serial = 0, timer, stopped = false;
    const decoder = new TextDecoder();
    function activity(api) {
        const size = api.rg_save();
        if (!size) return;
        const message = decoder.decode(new Uint8Array(api.memory.buffer, api.rg_saved(), size));
        const at = message.indexOf('|');
        choices = message.slice(at + 1);
        if (at > 0) visit(message.slice(0, at), true);
    }
    function anticipate(id, turn) {
        const part = routes.get(id);
        const index = sections.indexOf(id);
        const next = [...sections.slice(index + 1), ...sections.slice(0, index)]
            .map(key => routes.get(key)).find(name => name !== part);
        const idle = () => {
            if (turn === serial && next && !document.hidden && !navigator.connection?.saveData)
                compiled(next, 'low').catch(() => {});
        };
        if (window.requestIdleCallback) window.requestIdleCallback(idle);
        else setTimeout(idle, 1000);
    }
    async function visit(id, push = false) {
        if (stopped || !routes.has(id)) return;
        const turn = ++serial;
        const part = routes.get(id);
        clearTimeout(timer);
        status.textContent = current ? '' : 'Starting the gallery…';
        retry.hidden = true;
        function report(message) {
            retry.hidden = false;
            status.textContent = message;
            retry.onclick = () => {
                current?.surface.querySelector('canvas').focus({ preventScroll: true });
                binaries.get(part)?.controller.abort();
                binaries.delete(part);
                visit(id, push);
            };
        }
        if (!apps.has(part)) {
            const loading = current ? 'Loading section…' : 'Starting the gallery…';
            if (current) timer = setTimeout(() => {
                status.textContent = loading;
            }, 300);
            const slow = setTimeout(() => {
                if (turn === serial) report('Still loading…');
            }, 8000);
            try {
                const next = await launch(null, id, part, label, activity);
                if (turn !== serial) return next.stop();
                apps.set(part, next);
            } catch (error) {
                if (turn !== serial) return;
                clearTimeout(timer);
                report('Could not load this section.');
                return;
            } finally {
                clearTimeout(slow);
            }
        }
        clearTimeout(timer);
        const focused = surface.contains(document.activeElement);
        const keyboard = focused && document.activeElement.closest('.rg-tree');
        const next = apps.get(part);
        if (current !== next) {
            current?.park();
            current?.surface.remove();
            surface.append(next.surface);
        }
        status.textContent = '';
        retry.hidden = true;
        next.resume(current ? id : '', current === next ? undefined : choices);
        current = next;
        box.dataset.ready = 'true';
        if (focused && !next.surface.contains(document.activeElement)) {
            const selected = next.surface.querySelectorAll('[role=tab][aria-selected=true]');
            const tab = id.startsWith('glance-') ? selected[1] : selected[0];
            (keyboard && tab || next.surface.querySelector('canvas')).focus({ preventScroll: true });
        }
        if (!embedded && push) {
            const url = new URL(location.href);
            url.searchParams.set('section', id);
            history.pushState(history.state, '', url);
        }
        anticipate(id, turn);
    }
    function theme() {
        choices = root.dataset.preset + '|' + (root.dataset.mode === 'dark' ? 'Dark' : 'Light');
        current?.resume('', choices);
    }
    if (!embedded) {
        window.addEventListener('popstate', () => visit(address()));
        document.addEventListener('rg:theme', theme);
    }
    visit(embedded || address());
    return { surface, theme, stop() {
        stopped = true;
        ++serial;
        clearTimeout(timer);
        for (const app of apps.values()) app.stop();
        surface.remove();
    } };
}

const stage = document.querySelector('[data-gallery]');
if (stage) gallery(stage, stage.dataset.gallery, 'rusty-gui gallery');
