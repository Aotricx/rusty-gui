// Self-contained test file for headless CI. Embed the exact release assets so
// this test never needs a listening development server, port, or package install.
import {readFileSync, writeFileSync} from 'node:fs';
import {join,resolve} from 'node:path';
import {pathToFileURL} from 'node:url';
import {spawn} from 'node:child_process';
import {mkdtempSync, rmSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {createInterface} from 'node:readline';
import {once} from 'node:events';

const dir=resolve(process.argv[2]||'.private/www');
const load=name=>readFileSync(join(dir,name));
const moduleURL=source=>'data:text/javascript;base64,'+Buffer.from(source).toString('base64');
const host=load('host.mjs').toString()
    .replace('./scene3d.mjs',moduleURL(load('scene3d.mjs')))
    .replace('./scene.mjs',moduleURL(load('scene.mjs')))
    .replace('./access.mjs',moduleURL(load('access.mjs')))
    .replace('./files.mjs',moduleURL(load('files.mjs')))
    .replace('./media.mjs',moduleURL(load('media.mjs')));
// The static site runs as a separate, no-script document. srcdoc keeps
// same-origin test access and avoids touching the developer's browser profile.
const site=load('site.html').toString().replace('<link rel="stylesheet" href="./site.css">','<style>'+load('site.css')+'</style>');
const html=readFileSync('tests/browser.html','utf8')
    .replace('<link rel="stylesheet" href="./gallery.css">','<style>'+load('gallery.css')+'</style>')
    .replace('SITE_BASE64',Buffer.from(site).toString('base64'))
    .replace('./host.mjs',moduleURL(host))
    .replaceAll('./portable.wasm','data:application/wasm;base64,'+load('portable.wasm').toString('base64'));
const adaptive=process.argv.includes('--adaptive');
const path=join(dir,'..',adaptive?'browser-adaptive.html':'browser-ci.html');
writeFileSync(path,html.replace('data-adaptive="false"','data-adaptive="'+adaptive+'"'));
if(process.argv.includes('--prepare'))process.exit(0);
// Virtual-time dump-dom may return while asynchronous WASM compilation is
// still in flight. Consume the test's completion signal on a real frame clock.
const profile=mkdtempSync(join(tmpdir(),'rg-browser-'));
const browser=spawn(process.env.CHROME||'google-chrome',[
    '--headless','--no-first-run','--disable-background-networking',
    ...(adaptive ? ['--force-prefers-reduced-motion','--force-high-contrast'] : []),
    '--enable-logging=stderr','--window-size=1280,960','--user-data-dir='+profile,
    pathToFileURL(path).href
],{stdio:['ignore','ignore','pipe']});
// Wait until renderer helpers have also closed inherited stdio before cleaning the profile.
const done=once(browser,'close');
const timeout=setTimeout(()=>browser.kill(),60000);
const log=createInterface({input:browser.stderr});
let message='';
try {
    for await (const line of log) {
        const marker=line.indexOf('RG_TEST_RESULT ');
        if(marker<0)continue;
        message=line.slice(marker+15).split('"')[0];
        break;
    }
} finally {
    clearTimeout(timeout);
    browser.kill();
    await done;
    rmSync(profile,{recursive:true,force:true,maxRetries:3});
}
if(!message.startsWith('PASS browser gallery'))throw Error(message||'Chrome exited without completing the test');
console.log(message);
