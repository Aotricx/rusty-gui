// Behavior shared by every page: theme, menus, outline, copy buttons, search and media.
// Pages read and navigate without it. Each part below only enhances markup that is there.
const root = document.documentElement;
const dark = matchMedia('(prefers-color-scheme: dark)');
const still = matchMedia('(prefers-reduced-motion: reduce)');
const all = (selector, scope = document) => [...scope.querySelectorAll(selector)];

function remember(key, value) {
    try { localStorage.setItem(key, value); } catch (error) { /* Blocked storage. */ }
}

// Theme. The style sheet holds every preset in both appearances, so a change is two attributes.
function reflect() {
    for (const button of all('[data-set-preset]'))
        button.setAttribute('aria-pressed', String(button.dataset.setPreset === root.dataset.preset));
    for (const button of all('[data-set-mode]'))
        button.setAttribute('aria-pressed', String(button.dataset.setMode === root.dataset.choice));
    const style = getComputedStyle(root);
    for (const label of all('[data-value]'))
        label.textContent = style.getPropertyValue(label.dataset.value).trim();
}

function theme(change = {}) {
    const preset = change.preset || root.dataset.preset;
    const choice = change.choice || root.dataset.choice;
    const mode = choice === 'system' ? (dark.matches ? 'dark' : 'light') : choice;
    if (preset === root.dataset.preset && choice === root.dataset.choice && mode === root.dataset.mode) return;
    // A view transition runs this later, so listeners are told from in here: by then the page
    // carries the new preset and appearance for them to read.
    const commit = () => {
        root.dataset.preset = preset;
        root.dataset.choice = choice;
        root.dataset.mode = mode;
        reflect();
        document.dispatchEvent(new CustomEvent('rg:theme', { detail: { preset, mode } }));
    };
    if (document.startViewTransition && !still.matches) document.startViewTransition(commit);
    else commit();
    remember('rg-preset', preset);
    remember('rg-mode', choice);
}

// A saved preset that no longer exists would leave the page without its colors.
if (!document.querySelector(`[data-set-preset="${CSS.escape(root.dataset.preset)}"]`)) root.dataset.preset = 'lagoon';
reflect();
dark.addEventListener('change', () => theme());
document.addEventListener('click', event => {
    const button = event.target.closest('[data-set-preset], [data-set-mode]');
    if (button) theme({ preset: button.dataset.setPreset, choice: button.dataset.setMode });
});

// Popovers in the header: the theme chooser and, on narrow windows, the site menu.
function popover(opener, panel, show) {
    if (!opener || !panel) return;
    const set = open => {
        show(open);
        opener.setAttribute('aria-expanded', String(open));
        if (open) panel.querySelector('[aria-pressed="true"], a')?.focus({ preventScroll: true });
    };
    const isOpen = () => opener.getAttribute('aria-expanded') === 'true';
    opener.addEventListener('click', () => set(!isOpen()));
    document.addEventListener('pointerdown', event => {
        if (isOpen() && !panel.contains(event.target) && !opener.contains(event.target)) set(false);
    });
    document.addEventListener('keydown', event => {
        if (event.key !== 'Escape' || !isOpen()) return;
        set(false);
        opener.focus();
    });
    panel.addEventListener('focusout', event => {
        if (isOpen() && event.relatedTarget && !panel.contains(event.relatedTarget) && event.relatedTarget !== opener) set(false);
    });
}
const themePanel = document.getElementById('theme-panel');
popover(document.querySelector('[data-theme-open]'), themePanel, open => { themePanel.hidden = !open; });
const siteNav = document.getElementById('site-nav');
popover(document.querySelector('[data-menu-open]'), siteNav, open => siteNav.classList.toggle('is-open', open));

// The documentation menu folds away on narrow windows.
const side = document.getElementById('side');
if (side) {
    const toggle = document.createElement('button');
    toggle.type = 'button';
    toggle.className = 'side__toggle';
    const current = side.querySelector('[aria-current]')?.textContent;
    toggle.append(current ? `Documentation: ${current}` : 'Documentation', Object.assign(document.createElement('span'), { textContent: 'Browse' }));
    toggle.setAttribute('aria-expanded', 'false');
    side.classList.add('is-folded');
    side.prepend(toggle);
    toggle.addEventListener('click', () => {
        const folded = side.classList.toggle('is-folded');
        toggle.setAttribute('aria-expanded', String(!folded));
        toggle.lastChild.textContent = folded ? 'Browse' : 'Close';
    });
}

// Outline: mark the section being read.
const outline = all('.toc a');
if (outline.length) {
    const targets = outline.map(link => document.getElementById(decodeURIComponent(link.hash.slice(1))));
    let queued = false;
    const mark = () => {
        queued = false;
        const line = parseFloat(getComputedStyle(root).scrollPaddingTop) + 8;
        let active = 0;
        targets.forEach((target, index) => {
            if (target && target.getBoundingClientRect().top <= line) active = index;
        });
        // At the end of the page the last section may never reach the line.
        if (innerHeight + scrollY >= root.scrollHeight - 2) active = outline.length - 1;
        outline.forEach((link, index) => link.classList.toggle('is-current', index === active));
    };
    addEventListener('scroll', () => {
        if (!queued) { queued = true; requestAnimationFrame(mark); }
    }, { passive: true });
    mark();
}

// Copy buttons on code listings.
if (navigator.clipboard) {
    for (const block of all('.code')) {
        const button = document.createElement('button');
        button.type = 'button';
        button.className = 'copy';
        button.textContent = 'Copy';
        block.classList.add('has-copy');
        block.append(button);
        button.addEventListener('click', async () => {
            try {
                await navigator.clipboard.writeText(block.querySelector('pre').textContent);
                button.textContent = 'Copied';
                button.classList.add('is-done');
            } catch (error) {
                button.textContent = 'Press Ctrl+C';
            }
            setTimeout(() => { button.textContent = 'Copy'; button.classList.remove('is-done'); }, 1600);
        });
    }
}

// Search opens from its button, from "/" and from Ctrl+K or Command+K.
const typing = target => target.closest?.('input, textarea, select, [contenteditable], .rg-surface');
async function search() {
    const { open } = await import('./search.js');
    open();
}
for (const button of all('[data-search-open]')) button.addEventListener('click', search);
document.addEventListener('keydown', event => {
    const combo = (event.metaKey || event.ctrlKey) && event.key.toLowerCase() === 'k';
    if (!combo && (event.key !== '/' || event.metaKey || event.ctrlKey || event.altKey || typing(event.target))) return;
    if (combo && event.target.closest?.('.rg-surface')) return;
    event.preventDefault();
    search();
});

// Recordings play while they are on screen, unless the reader prefers less motion. A button
// pauses each one. It replaces the browser's control bar, which would cover the recording.
const clips = all('video[data-clip]');
if (clips.length && 'IntersectionObserver' in window) {
    const watch = new IntersectionObserver(entries => {
        for (const entry of entries) {
            const clip = entry.target;
            if (entry.isIntersecting && !still.matches && !clip.dataset.held) clip.play().catch(() => {});
            else clip.pause();
        }
    }, { threshold: .4 });
    for (const clip of clips) {
        const button = document.createElement('button');
        button.type = 'button';
        button.className = 'clip__toggle';
        const label = () => {
            button.textContent = clip.paused ? 'Play' : 'Pause';
            button.setAttribute('aria-label', `${clip.paused ? 'Play' : 'Pause'} recording: ${clip.getAttribute('aria-label')}`);
        };
        clip.removeAttribute('controls');
        clip.after(button);
        clip.addEventListener('play', label);
        clip.addEventListener('pause', label);
        button.addEventListener('click', () => {
            if (clip.paused) {
                delete clip.dataset.held;
                clip.play().catch(() => {});
            } else {
                clip.dataset.held = 'true';
                clip.pause();
            }
        });
        label();
        watch.observe(clip);
    }
}

for (const button of all('[data-motion-play]'))
    button.addEventListener('click', () => button.closest('[data-motion]').classList.toggle('is-on'));

if (document.querySelector('[data-demo], [data-gallery]')) import('./demo.js');
