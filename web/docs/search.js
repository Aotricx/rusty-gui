// Search over the headings and text of every page. The index is fetched on first use.
const site = new URL('../', import.meta.url);
const escape = text => text.replace(/[&<>"]/g, c => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;' }[c]));
let index, dialog, input, list, opener, selected = 0, shown = [];

function load() {
    index ??= fetch(new URL('search.json', import.meta.url))
        .then(response => { if (!response.ok) throw Error(`Search index: ${response.status}`); return response.json(); })
        .then(entries => entries.map(entry => ({
            ...entry,
            where: `${entry.h} ${entry.t}`.toLowerCase(),
            text: entry.x.toLowerCase(),
        })));
    return index;
}

function rank(entries, words) {
    const found = [];
    for (const entry of entries) {
        let score = 0;
        for (const word of words) {
            const heading = entry.h.toLowerCase().indexOf(word);
            const title = entry.where.indexOf(word);
            const body = entry.text.indexOf(word);
            if (heading < 0 && title < 0 && body < 0) { score = 0; break; }
            if (heading >= 0) score += heading === 0 ? 14 : 9;
            else if (title >= 0) score += 4;
            if (body >= 0) score += 1 + Math.max(0, 2 - body / 400);
        }
        if (score) found.push({ entry, score: score - entry.h.length / 400 });
    }
    return found.sort((a, b) => b.score - a.score).slice(0, 24).map(match => match.entry);
}

function excerpt(entry, words) {
    const first = Math.min(...words.map(word => entry.text.indexOf(word)).filter(at => at >= 0), Infinity);
    const from = Number.isFinite(first) ? Math.max(0, first - 60) : 0;
    let text = escape((from ? '…' : '') + entry.x.slice(from, from + 180));
    for (const word of words) {
        const safe = escape(word).replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
        text = text.replace(new RegExp(`(${safe})(?![^<]*>)`, 'gi'), '<mark>$1</mark>');
    }
    return text;
}

function select(next) {
    const options = list.querySelectorAll('a');
    if (!options.length) return;
    selected = (next + options.length) % options.length;
    options.forEach((option, at) => option.setAttribute('aria-selected', String(at === selected)));
    options[selected].scrollIntoView({ block: 'nearest' });
    input.setAttribute('aria-activedescendant', options[selected].id);
}

async function update() {
    const words = input.value.toLowerCase().split(/\s+/).filter(Boolean);
    let entries;
    try { entries = await load(); }
    catch (error) {
        list.innerHTML = '<li class="search__empty">Search is unavailable right now.</li>';
        return;
    }
    if (!words.length) {
        list.innerHTML = `<li class="search__empty">Search ${entries.length} sections of the documentation.</li>`;
        input.removeAttribute('aria-activedescendant');
        return;
    }
    shown = rank(entries, words);
    list.innerHTML = shown.length ? shown.map((entry, at) => {
        const href = new URL(entry.p + (entry.a ? `#${entry.a}` : ''), site);
        const trail = entry.h && entry.h !== entry.t ? `<small>${escape(entry.t)}</small>` : '';
        return `<li role="presentation"><a role="option" id="search-${at}" href="${escape(href.href)}" aria-selected="false">` +
            `<strong>${escape(entry.h || entry.t)}</strong>${trail}<span>${excerpt(entry, words)}</span></a></li>`;
    }).join('') : `<li class="search__empty">Nothing matches “${escape(input.value)}”.</li>`;
    select(0);
}

function close() {
    if (!dialog?.isConnected) return;
    dialog.remove();
    for (const element of document.body.children) element.inert = false;
    opener?.focus?.({ preventScroll: true });
}

function build() {
    dialog = document.createElement('div');
    dialog.className = 'search';
    dialog.setAttribute('role', 'dialog');
    dialog.setAttribute('aria-modal', 'true');
    dialog.setAttribute('aria-label', 'Search the documentation');
    dialog.innerHTML = '<div class="search__box"><label class="search__field"><span>Search</span>' +
        '<input type="search" role="combobox" aria-expanded="true" aria-controls="search-results" ' +
        'aria-autocomplete="list" autocomplete="off" autocapitalize="off" spellcheck="false" ' +
        'placeholder="Widgets, tokens, platforms…"></label>' +
        '<ul class="search__results" id="search-results" role="listbox" aria-label="Results"></ul>' +
        '<p class="search__hint"><span><kbd>↑</kbd> <kbd>↓</kbd> to move</span><span><kbd>Enter</kbd> to open</span>' +
        '<span><kbd>Esc</kbd> to close</span></p></div>';
    input = dialog.querySelector('input');
    list = dialog.querySelector('ul');
    input.addEventListener('input', update);
    dialog.addEventListener('pointerdown', event => { if (event.target === dialog) close(); });
    dialog.addEventListener('keydown', event => {
        if (event.key === 'Escape') { event.preventDefault(); close(); }
        else if (event.key === 'ArrowDown') { event.preventDefault(); select(selected + 1); }
        else if (event.key === 'ArrowUp') { event.preventDefault(); select(selected - 1); }
        else if (event.key === 'Enter' && event.target === input) {
            const choice = list.querySelectorAll('a')[selected];
            if (choice) { event.preventDefault(); choice.click(); }
        }
    });
    // A result on the page already open only moves to its section.
    list.addEventListener('click', event => { if (event.target.closest('a')) close(); });
}

export function open() {
    if (dialog?.isConnected) { input.focus(); return; }
    if (!dialog) build();
    opener = document.activeElement;
    for (const element of document.body.children) element.inert = true;
    document.body.append(dialog);
    input.value = '';
    input.focus();
    update();
}
