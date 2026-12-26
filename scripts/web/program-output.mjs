// Observe the program in a separate Chromium process, as an OBS Browser Source would.
import assert from 'node:assert/strict';
import {createServer} from 'node:http';
import {readFile} from 'node:fs/promises';
import puppeteer from 'puppeteer';

const web = new URL('../../web/', import.meta.url);
let acknowledgement;
let state = {current: {revision: 1, scene: 'first'}};
const listen = async server => {
  await new Promise(resolve => server.listen(0, '127.0.0.1', resolve));
  return `http://127.0.0.1:${server.address().port}`;
};
const radar = createServer((request, response) => {
  const revision = new URL(request.url, state.app_origin).searchParams.get('obs-output');
  response.setHeader('content-type', 'text/html');
  response.end(`<!doctype html><p>Radar source ${Number(revision)}</p><script>
    if (location.hash !== '#scene=broken') {
      parent.postMessage({hookechoProgramReady: ${JSON.stringify(revision)}}, '*');
    }
  </script>`);
});
state.app_origin = await listen(radar);
const program = createServer(async (request, response) => {
  switch (request.url) {
    case '/program-state.json':
      response.end(JSON.stringify(state));
      return;
    case '/program-ready': {
      let body = '';
      for await (const chunk of request) body += chunk;
      acknowledgement = {revision: Number(body), nonce: request.headers['x-hookecho-ready']};
      response.statusCode = 204;
      response.end();
      return;
    }
    case '/':
    case '/program.js': {
      const script = request.url.endsWith('.js');
      response.setHeader('content-type', script ? 'application/javascript' : 'text/html');
      response.end(await readFile(new URL(script ? 'program.js' : 'program.html', web)));
      return;
    }
    default:
      response.statusCode = 404;
      response.end();
  }
});
const url = await listen(program);
let browser;
try {
  browser = await puppeteer.launch({headless: true, executablePath: process.env.CHROME_BIN ?? '/usr/bin/chromium',
    args: ['--no-sandbox']});
  const page = await browser.newPage();
  const wait = ms => new Promise(resolve => setTimeout(resolve, ms));
  await page.goto(url);
  const visible = revision => page.waitForFunction(revision =>
    document.querySelector('iframe.on-air')?.src.includes(`obs-output=${revision}#`),
    {timeout: 8000}, revision);
  await visible(1);
  state.outlook = ["Map center · NWS forecast", "Test graphic"];
  await page.waitForFunction(() => !document.querySelector('#outlook').hidden, {timeout: 4500});
  state.outlook = null;
  state.banner = "Tornado Warning · Test";
  await page.waitForFunction(() => {
    const el = document.querySelector('#bulletin');
    return document.querySelector('#outlook').hidden && !el.hidden && el.textContent === 'Tornado Warning · Test';
  }, {timeout: 4500});
  state.banner = null;
  await page.waitForFunction(() => document.querySelector('#bulletin').hidden, {timeout: 4500});
  state.pending = {revision: 2, scene: 'broken', nonce: 'first-stage'};
  await wait(1100);
  await visible(1);
  assert.equal(acknowledgement, undefined);
  // Reuse the number to simulate reconnecting to a restarted origin after a dropped staging update.
  state.pending = {revision: 2, scene: 'prepared', nonce: 'other-stage'};
  for (let attempt = 0; !acknowledgement && attempt < 15; attempt++) await wait(200);
  assert.deepEqual(acknowledgement, {revision: 2, nonce: 'other-stage'});
  await visible(1);
  state.current = {revision: 2, scene: 'prepared'};
  state.pending = null;
  await visible(2);
  await page.reload();
  await visible(2);
  console.log('Program kept the last working scene, switched on take, and restored on reload.');
} finally {
  await browser?.close();
  radar.close();
  program.close();
}
