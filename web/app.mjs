// The page of an app built with rusty_gui::platform::web. What follows # in the address is the
// route the app starts with.
import { mount } from './host.mjs';
const root = document.getElementById('app');
try {
    await mount(root, new URL('./app.wasm', import.meta.url), {
        back: true,
        route: decodeURIComponent(location.hash.slice(1)).slice(0, 1024),
        dark: matchMedia('(prefers-color-scheme: dark)').matches
    });
} catch (error) {
    console.error(error);
    const status = root.querySelector('[role=status]');
    if (status) status.textContent = 'The app could not start. Reload the page to try again.';
}
