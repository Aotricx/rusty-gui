// The example keeps drafts and navigation in one instance, even while reading the guide.
const figure = document.querySelector('[data-demo-workplace]');
const preview = figure.querySelector('.work-preview');
const run = figure.querySelector('[data-run]');
const status = preview.querySelector('[role=status]');
const panel = figure.querySelector('dialog');
const surface = panel.querySelector('.demo__frame');
const expand = panel.querySelector('[data-expand]');
const small = matchMedia('(max-width: 640px), (pointer: coarse)');
let app;

function present(full) {
    if (panel.open) panel.close();
    preview.hidden = true;
    if (full) panel.showModal();
    else panel.show();
    expand.textContent = full ? 'Exit full screen' : 'Full screen';
    surface.querySelector('canvas')?.focus({ preventScroll: true });
}
function read() {
    panel.close();
    preview.hidden = false;
    run.focus({ preventScroll: true });
}

run.hidden = false;
run.addEventListener('click', async () => {
    if (app) return present(small.matches);
    if (run.disabled) return;
    run.disabled = true;
    status.textContent = 'Starting Workplace…';
    try {
        const { mount } = await import('./rt/host.mjs');
        present(small.matches);
        app = await mount(surface, new URL('./rt/workplace_web.wasm', import.meta.url), {
            dark: document.documentElement.dataset.mode === 'dark',
        });
        status.textContent = '';
        run.textContent = 'Resume the app';
        if (panel.open) surface.querySelector('canvas')?.focus({ preventScroll: true });
    } catch (error) {
        console.error(error);
        read();
        status.textContent = 'Could not start Workplace. Try again.';
    } finally {
        run.disabled = false;
    }
});
panel.querySelector('[data-return]').addEventListener('click', read);
panel.addEventListener('cancel', event => { event.preventDefault(); read(); });
expand.addEventListener('click', () => present(!panel.matches(':modal')));
small.addEventListener('change', () => {
    if (small.matches && panel.open) present(true);
});
surface.addEventListener('wheel', event => {
    if (!surface.contains(document.activeElement)) event.stopPropagation();
}, { capture: true, passive: true });
