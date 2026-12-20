// Applies the saved theme before the first paint, which is why this is a classic script
// in the head and not part of the module that loads later.
(function () {
    var root = document.documentElement, preset = 'lagoon', choice = 'system';
    try {
        preset = localStorage.getItem('rg-preset') || preset;
        choice = localStorage.getItem('rg-mode') || choice;
    } catch (error) { /* Storage can be blocked. The defaults still apply. */ }
    if (choice !== 'light' && choice !== 'dark') choice = 'system';
    root.dataset.preset = preset;
    root.dataset.choice = choice;
    root.dataset.mode = choice === 'system'
        ? (matchMedia('(prefers-color-scheme: dark)').matches ? 'dark' : 'light')
        : choice;
})();
