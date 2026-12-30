// Run alongside run.sh. Refresh its JS for each revision, keeping the same archives.
// Reports median main-thread milliseconds per operation, excluding GPU presentation.
import puppeteer from 'puppeteer';

const browser = await puppeteer.launch({ args: ['--no-sandbox'], executablePath: process.env.CHROME_PATH });
try {
  const page = await browser.newPage();
  await page.setViewport({ width: 1400, height: 980 });
  const url = process.env.HOOKECHO_PREVIEW_URL || 'http://127.0.0.1:4363/';
  await page.goto(new URL('data.mjs', url).href);
  for (const station of ['KTLX', 'KBMX', 'KTLH']) {
    const timings = await page.evaluate(async (station) => {
      const { decode, visibleCells } = await import('./data.mjs');
      const { render } = await import('./render.mjs');
      const meta = await (await fetch(station + '.json')).json();
      const bytes = await (await fetch(station + '.bin')).arrayBuffer();
      const canvas = document.createElement('canvas'), layer = document.createElement('canvas');
      canvas.style.cssText = 'width:1100px;height:750px;position:absolute;left:0;top:0';
      document.body.append(canvas);

      async function median(fn, batch = 1, count = 11) {
        const times = [];
        for (let i = 0; i < count + 4; i++) {
          await new Promise((resolve) => requestAnimationFrame(resolve));
          const start = performance.now();
          for (let j = 0; j < batch; j++) fn(i * batch + j);
          if (i >= 4) times.push((performance.now() - start) / batch);
        }
        return Number(times.sort((a, b) => a - b)[Math.floor(count / 2)].toFixed(3));
      }

      const result = {};
      const state = { view: '3d', tilt: 0.51, zoom: 1, scale: 1, slice: 0 };
      result.decode = await median(() => { state.data = decode(meta, bytes); });
      const filter = (floor, slice = null) => { state.floor = floor; state.visible = visibleCells(state.data, floor, slice); };
      result.filter = await median((i) => filter(15 + i % 30), 4, 13);
      result.section = await median((i) => filter(35, (i % 160 - 80) / 2), 16);
      state.selected = state.data.peak;
      const draw = (i, fast = false) => {
        state.angle = -0.37 + i * 0.01;
        render(canvas, layer, state, fast);
      };
      filter(35);
      result.orbit = await median((i) => draw(i, true));
      result.full = await median(draw);
      result.select = await median((i) => {
        state.selected = state.visible.cells[i * 26];
        render(canvas, layer, state, false);
      });
      filter(15);
      result.dense = await median(draw);
      state.view = 'top';
      result.top = await median((i) => {
        state.zoom = 0.95 + i * 0.01;
        draw(i);
      });
      state.view = 'slice';
      state.zoom = 1;
      result.slice = await median((i) => {
        state.slice = (i - 7) * 0.5;
        filter(35, state.slice);
        draw(i);
      }, 3);
      canvas.remove();
      return result;
    }, station);
    console.log(station, timings);
  }
} finally {
  await browser.close();
}
