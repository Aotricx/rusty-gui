// Run with node --test against a generated docs directory.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { rank } from '../web/docs/finder.mjs';

const file = path => readFileSync((process.env.SITE || '.private/site') + '/' + path);
const read = path => file(path).toString('utf8');
const items = [...read('all-widgets/index.html').matchAll(/data-item="([^"]+)" data-words="([^"]*)"/g)]
    .map(([, name, words]) => ({ name, words }));

test('every tile opens its own readable example, including without scripts', () => {
    assert.ok(items.length > 300);
    assert.equal(new Set(items.map(i => i.name.toLowerCase())).size, items.length);
    for (const {name} of items) {
        const page = read('all-widgets/' + name.toLowerCase() + '/index.html');
        const title = page.match(/<h1>([^<]+)<\/h1>/)?.[1];
        assert.ok(title, name);
        if (name === 'HeartRate') {
            assert.equal(title, 'Heart rate');
            assert.ok(page.includes('HeartRate'));
        }
        assert.match(page, /<code>/);
        assert.match(page, /data-live/);
        const related = page.match(/<nav class="related".*?<\/nav>/s)?.[0] || '';
        const neighbors = [...related.matchAll(/href="\.\.\/(\w+)\/"/g)];
        assert.ok(related.includes('Read the guide') && neighbors.length, name+' needs related reading');
        for (const [,slug] of neighbors) {
            assert.ok(items.some(i => i.name.toLowerCase() === slug), name+' links to '+slug);
        }
        for (const mode of ['dark','light']) {
            const path = 'assets/shots/widget-'+name+'-'+mode+'.webp';
            assert.equal(file(path).toString('ascii',8,12),'WEBP',path);
        }
    }
});

test('search by task, familiar names and spelling mistakes', () => {
    for (const [term, name] of Object.entries({
        dropdown: 'PickList', select: 'PickList', bpm: 'HeartRate', pulse: 'HeartRate',
        'something for a heart rate': 'HeartRate', thermostat: 'Thermostat', heater: 'Thermostat',
        'a table that sorts': 'Table', 'sort columns': 'Table', password: 'SecureInput',
        switch: 'Switch', checkbox: 'Checkbox', 'radio button': 'Radio', 'volume knob': 'Slider',
        login: 'SecureInput', 'qr code': 'QrCode', 'pick a date': 'DatePicker',
        stopwatch: 'TimerCard', battery: 'DeviceBatteries', 'daily steps': 'StepsToday',
        'bar graph': 'BarChart', 'pie chart': 'RingGauge', weather: 'WeatherPanel',
        chat: 'Conversation', 'text field': 'TextBox', 'send message': 'Composer',
        'file explorer': 'FileBrowser', 'loading spinner': 'ProgressRing',
        'star rating': 'StarRating', 'music player': 'NowPlaying',
        thermosat: 'Thermostat', 'haert rate': 'HeartRate', dropdwn: 'PickList',
    })) {
        assert.equal(rank(items, term)[0]?.name, name, term);
    }
    assert.deepEqual(rank(items, 'zzzzzzzz'), []);
});

test('every public Widget implementation has a working example', () => {
    // Rustdoc expands all the macros and follows glob re-exports. The generic
    // implementations are exposed through the concrete aliases people use.
    const docs = read('api/rusty_gui/widget/trait.Widget.html');
    const implementations = new Set([...docs.matchAll(/id="impl-Widget-for-(\w+)/g)].map(m => m[1]));
    assert.ok(implementations.has('Button'), 'Cannot read Widget implementations from rustdoc');
    const examples = new Set(items.map(i => i.name));
    const aliases = {
        Box: [], Rc: ['Shared'], TextField: ['TextBox','TextEditor'],
        OrientedSlider: ['Slider','VerticalSlider'], PointerArea: ['Hover','MouseArea','Opaque'],
        ScenePanel: ['DaylightPanel','TideChart','HabitGarden','Scoreboard'],
        WorldLog: ['StarterRise','Hearth','NestBox','Fireflies','Volcano','ButterflyHouse'],
    };
    const missing = [...implementations].flatMap(name => aliases[name] || [name])
        .filter(name => !examples.has(name));
    assert.deepEqual(missing, [], 'Add missing examples in examples/finder/samples.rs: '+missing.join(', '));
});
