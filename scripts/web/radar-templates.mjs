// Exercise every FlexLayout template on the release radar, including the canvas picker.
import assert from "node:assert/strict";
import puppeteer from "puppeteer";
import { installUiTargets, targetPoint, clickTarget } from "./fixtures/ui.mjs";
import { fixtureRadar } from "./fixtures/radar.mjs";

const base = process.env.HOOKECHO_BASE_URL ?? "http://127.0.0.1:4399/";
const browser = await puppeteer.launch({
  executablePath: process.env.CHROME_BIN,
  args: ["--no-sandbox", "--enable-unsafe-swiftshader", "--use-gl=angle", "--use-angle=swiftshader"],
});
const page = await browser.newPage();
const errors = [];
page.on("pageerror", (error) => errors.push(error.message));
const selector = "#radar-desktop [data-tool]";
try {
  await installUiTargets(page);
  await page.setBypassServiceWorker(true);
  await page.setViewport({ width: 1468, height: 950, deviceScaleFactor: 1.25 });
  await page.evaluateOnNewDocument(() => {
    if (!localStorage.getItem("hookecho-settings"))
      localStorage.setItem(
        "hookecho-settings",
        JSON.stringify({
          setup_done: true,
          default_site: "KDMX",
          seeded_workspaces: true,
          radar_feed: "ArchiveOnly",
          mute_alerts: true,
        }),
      );
  });
  await fixtureRadar(page, { loopFrames: true, emptyOverlays: true, appOrigin: new URL(base).origin });
  await page.goto(base + "#goto=KDMX,-93.72,41.73,9,2022-03-05T23:25:00Z", { waitUntil: "domcontentloaded" });
  await page.waitForSelector(selector);
  const wait = async (ms = 350) => new Promise((r) => setTimeout(r, ms));
  const shot = async (name) =>
    process.env.HOOKECHO_LAYOUT_OUTPUT &&
    page.screenshot({ path: process.env.HOOKECHO_LAYOUT_OUTPUT + "/" + name + ".png" });

  const area = async (selector) =>
    page.$eval(selector, (el) => {
      const { x, y, width: w, height: h } = el.getBoundingClientRect();
      return { x, y, w, h };
    });
  const slide = async (selector, dx, dy) => {
    const b = await area(selector);
    const x = b.x + b.w / 2,
      y = b.y + b.h / 2;
    await page.mouse.move(x, y);
    await page.mouse.down();
    await page.mouse.move(x + dx, y + dy, { steps: 8 });
    await page.mouse.up();
    await wait();
  };
  await page.waitForSelector(".rr-logo");
  await targetPoint(page, "Radar color scale");
  await wait(800);
  const tab = (name) => "#flexlayout-tabbutton-dock-" + name;
  const searchTools = 'button[aria-label="Search tools and products"]';
  const checkTools = async (docked) => {
    assert.equal((await page.$$(searchTools)).length, 1, "one catalog shortcut per workspace");
    assert.equal(await page.$('.rd-workspace header button[aria-label="Tools"]'), null);
    const host = docked
      ? ".flexlayout__tabset_tabbar_outer:has(" + tab("Tools") + ")"
      : ".rd-workspace header";
    assert.ok(await page.$eval(host + " " + searchTools, (el) => {
      const r = el.getBoundingClientRect();
      return document.elementFromPoint(r.x + r.width / 2, r.y + r.height / 2)?.closest("button") === el;
    }), "catalog search must be reachable");
  };
  const splitter = ".flexlayout__row > .flexlayout__splitter_horz";
  const map = () => area("#hookecho");
  const undo = () => page.click('[title="Undo layout change"]');
  const redo = () => page.click('[title="Redo layout change"]');
  const full = await map();
  const gallery = async () => {
    await page.click(".rd-templates");
    await page.waitForSelector(".rt-compact[open]");
    assert.ok(await page.$eval(".rt-compact", (dialog) => {
      const r = dialog.getBoundingClientRect();
      const anchor = document.querySelector('.rd-templates[aria-expanded="true"]').getBoundingClientRect();
      return r.top >= anchor.bottom && r.left >= 0 && r.right <= innerWidth && r.bottom <= innerHeight;
    }), "layout map fits below the header");
    const selected = await page.$eval(".rd-workspace", (workspace) => workspace.dataset.templateId);
    if (selected && selected !== "flex") {
      assert.deepEqual(await page.$$eval('.rt-maps [aria-pressed="true"]', (buttons) =>
        buttons.map((b) => [b.dataset.template, b === document.activeElement])), [[selected, true]]);
    }
  };
  const diagrams = new Map();
  const inUse = async (id) => {
    await page.waitForSelector('[data-mode="use"][data-template-id="' + id + '"]');
    await page.waitForSelector(".rd-map");
    await wait();
    assert.equal(await page.$(".rd-move, .rd-done, .rd-content [draggable=true], .rt-dialog"), null);
    assert.ok(
      await page.$$eval(".flexlayout__splitter_handle", (els) =>
        els.every((el) => getComputedStyle(el).visibility === "hidden"),
      ),
    );
    const trigger = await page.$eval(".rd-templates", (el) => ({
      title: el.title, name: el.getAttribute("aria-label"), width: el.offsetWidth,
      text: el.innerText.trim(), icon: el.querySelector(".rt-map")?.innerHTML,
    }));
    assert.ok(trigger.icon && !trigger.text && trigger.width <= 64, id);
    if (diagrams.has(id)) {
      const { name, icon } = diagrams.get(id);
      assert.equal(trigger.icon, icon);
      assert.equal(trigger.title, "Change layout · " + name);
      assert.ok(trigger.name.includes(name));
    }
  };
  const select = async (id) => {
    await page.click('[data-template="' + id + '"]');
    await inUse(id);
  };
  const edit = async () => {
    await page.click(".rd-edit");
    await page.waitForSelector('[data-mode="edit"] .rd-move');
    await wait();
  };
  assert.equal(await page.$(".rd-layout"), null);
  await page.click(".rr-bar [aria-haspopup]");
  await page.waitForSelector('[data-target="Radar templates"]');
  await page.click('[data-target="Radar templates"]');
  await page.waitForSelector(".rt-dialog[open]");
  await page.keyboard.press("Escape");
  await page.waitForSelector('[data-target="Saved layouts"]');
  await clickTarget(page, "Saved layouts");
  await clickTarget(page, "Browse templates");
  await page.waitForSelector(".rt-dialog[open]");
  const photos = await page.$$eval("[data-template] img", async (images) => {
    await Promise.all(images.map((image) => image.decode()));
    return images.map((image) => image.currentSrc);
  });
  assert.equal(new Set(photos).size, 10);
  assert.deepEqual(
    photos.map((url) => new URL(url).pathname.split("/").pop().split("-thumb-")[0]),
    await page.$$eval("[data-template]", (cards) =>
      cards.map((card) => "radar-preview-" + card.dataset.template),
    ),
  );
  const fullPhotos = () =>
    page.evaluate(
      () =>
        performance
          .getEntriesByType("resource")
          .filter((entry) => /\/radar-preview-[a-z]+-[A-Z0-9]{8}\.webp$/.test(entry.name)).length,
    );
  assert.equal(await fullPhotos(), 0, "opening the gallery should only fetch thumbnails");
  await shot("templates");
  await page.click(".rt-enlarge");
  for (const thumb of photos) {
    const prefix = thumb.split("-thumb-")[0];
    await page.waitForFunction(
      (prefix) => {
        const image = document.querySelector(".rt-preview[open] img");
        return image?.currentSrc.startsWith(prefix) && image.naturalWidth === 1468;
      },
      {},
      prefix,
    );
    if (thumb === photos[0]) await shot("screenshot");
    await page.keyboard.press("ArrowRight");
  }
  await page.waitForSelector('.rt-preview img[alt="Open sky default layout"]');
  await page.keyboard.press("ArrowLeft");
  await page.waitForSelector('.rt-preview img[alt="Panorama default layout"]');
  await page.click('[aria-label="Next screenshot"]');
  await page.waitForSelector('.rt-preview img[alt="Open sky default layout"]');
  await page.keyboard.press("Escape");
  await page.waitForSelector(".rt-preview", { hidden: true });
  assert.ok(await page.$(".rt-dialog[open]"));
  assert.equal(await page.$(".rd-layout"), null);
  await page.locator(".rt-filter ::-p-text(Monitoring)").click();
  const visibleCards = ".rt-card:not([hidden])";
  assert.deepEqual(
    await page.$$eval(visibleCards + " [data-template]", (buttons) => buttons.map((b) => b.dataset.template)),
    ["watch", "wide"],
  );
  await page.click(visibleCards + " .rt-enlarge");
  for (const name of ["Warning desk", "Panorama", "Warning desk"]) {
    await page.waitForSelector(`.rt-preview img[alt="${name} default layout"]`, { timeout: 4000 });
    await page.keyboard.press("ArrowRight");
  }
  await page.keyboard.press("Escape");
  await page.waitForSelector(".rt-preview", { hidden: true });
  await page.locator(".rt-filter ::-p-text(All)").click();
  assert.equal((await page.$$(visibleCards)).length, 10);
  await page.keyboard.press("Escape");
  await targetPoint(page, "Use Midnight");
  await clickTarget(page, "Browse templates");
  await page.waitForSelector(".rt-dialog[open]");
  const ids = await page.$$eval("[data-template]", (els) => els.map((e) => e.dataset.template));
  assert.equal(new Set(ids).size, 10);
  const maps = new Set();
  const canvas = await page.$("#hookecho");
  const scene = () => {
    const hash = new URL(page.url()).hash;
    assert.ok(hash.startsWith("#scene="));
    const { workspace, time_mode, times, radar_sources } = JSON.parse(
      Buffer.from(hash.slice(7), "base64url"),
    );
    return { panes: workspace.panes, time_mode, times, radar_sources };
  };
  await page.waitForFunction(() => location.hash.startsWith("#scene="));
  // The share URL follows the rendered view asynchronously.
  const waitForPanes = (count, secondProduct) =>
    page.waitForFunction(
      (count, secondProduct) => {
        const { panes } = JSON.parse(
          atob(location.hash.slice(7).replaceAll("-", "+").replaceAll("_", "/")),
        ).workspace;
        return panes.length === count && (!secondProduct || panes[1]?.moment === secondProduct);
      },
      {},
      count,
      secondProduct,
    );
  const waitForMode = (mode) =>
    page.waitForFunction(
      (expected) =>
        location.hash.startsWith("#scene=") &&
        JSON.parse(atob(location.hash.slice(7).replaceAll("-", "+").replaceAll("_", "/"))).time_mode ===
          expected,
      {},
      mode,
    );
  // FlexLayout keeps inactive tabs mounted. Only use controls a person can see and click.
  const timeAction = async (label) => {
    const button = await page.waitForFunction(
      (label) =>
        Array.from(document.querySelectorAll(".rd-live:enabled")).find((button) => {
          const r = button.getBoundingClientRect();
          return (
            button.textContent.trim() === label &&
            document.elementFromPoint(r.x + r.width / 2, r.y + r.height / 2)?.closest("button") === button
          );
        }),
      { timeout: 10000 },
      label,
    );
    assert.ok(
      await button.evaluate((el) => {
        const r = el.getBoundingClientRect();
        // Rounded corners are outside the hit area. Check each edge for clipping.
        const hit = (x, y) => document.elementFromPoint(x, y)?.closest("button") === el;
        const cx = r.x + r.width / 2;
        const cy = r.y + r.height / 2;
        return (
          el.scrollWidth <= el.clientWidth &&
          el.scrollHeight <= el.clientHeight &&
          hit(r.left + 2, cy) &&
          hit(r.right - 2, cy) &&
          hit(cx, r.top + 2) &&
          hit(cx, r.bottom - 2)
        );
      }),
      label + " clipped",
    );
    return button.asElement();
  };
  const original = scene();
  assert.equal(original.panes[0].site, "KDMX");
  // An existing, unmodified copy of the original Compare layout should
  // open the full-width version, even after selecting another tab.
  const seedOldCompare = (profile, width) =>
    page.evaluate(
      (profile, width) => {
        const row = (weight, ...children) => ({ type: "row", weight, children });
        const tabs = (weight, ...names) => ({
          type: "tabset",
          weight,
          selected: names.length - 1,
          children: names.map((component) => ({ type: "tab", component })),
        });
        localStorage.setItem(
          "hookecho-template-v1:compare:" + profile,
          JSON.stringify(
            row(
              100,
              row(width, tabs(56, "Views", "Tools"), tabs(44, "Station")),
              tabs(79 - width, "Map"),
              row(21, tabs(50, "Products"), tabs(18, "Scale"), tabs(32, "Playback")),
            ),
          ),
        );
      },
      profile,
      width,
    );
  // An untouched Station console from the previous release should not keep
  // taking a quarter of the screen. Preserve its tab selection on upgrade.
  await page.evaluate(() => {
    const panel = (weight, ...tabs) => ({
      type: "tabset",
      weight,
      selected: tabs.includes("Tools") ? 1 : 0,
      children: tabs.map((component) => ({ type: "tab", component })),
    });
    localStorage.setItem(
      "hookecho-template-v1:station:",
      JSON.stringify({
        type: "row",
        children: [
          {
            type: "row",
            weight: 25,
            children: [
              panel(31, "Station"),
              panel(43, "Products", "Tools"),
              panel(13, "Scale"),
              panel(13, "Playback", "Views"),
            ],
          },
          panel(75, "Map"),
        ],
      }),
    );
  });
  await seedOldCompare("", 17);
  for (const [i, id] of ids.entries()) {
    if (i) await gallery();
    await select(id);
    if (!i) {
      const actions = await area(".rd-actions");
      await gallery();
      assert.deepEqual(await area(".rd-actions"), actions, "opening the picker keeps the action buttons in place");
      await page.keyboard.press("m");
      assert.equal(await page.$(".he-speech"), null, "voice stays inactive inside the picker");
      await page.keyboard.press("PageDown");
      assert.ok(await page.$(".rt-maps [data-template]:focus"), "the picker retains keyboard focus");
      const cards = await page.$$eval(".rt-maps [data-template]", (buttons) =>
        buttons.map((b) => [b.dataset.template, { name: b.innerText.trim(), icon: b.querySelector(".rt-map").innerHTML }]),
      );
      assert.equal(cards[0][0], "station");
      assert.deepEqual(new Set(cards.map(([id]) => id)), new Set(ids));
      assert.equal(new Set(cards.map(([, item]) => item.icon)).size, 10);
      for (const [id, item] of cards) diagrams.set(id, item);
      await page.keyboard.press("Home");
      await page.keyboard.press("ArrowRight");
      await page.keyboard.press("ArrowDown");
      assert.equal(await page.evaluate(() => document.activeElement.dataset.template), cards[3][0]);
      await page.keyboard.press("Escape");
      await page.waitForSelector('.rd-templates[aria-expanded="false"]:focus');
      await page.keyboard.press("Enter");
      await page.waitForSelector(".rt-compact[open]");
      await page.mouse.click(900, 240);
      await page.waitForSelector(".rt-dialog", { hidden: true });
      await inUse(id);
    }
    const actions = await page.$$eval('header [aria-label="Radar actions"] > button', (buttons) =>
      buttons.map((button) => ({
        name: button.getAttribute("aria-label"),
        iconOnly: !!button.querySelector("svg") && !button.innerText.trim() && !!button.title,
        border: getComputedStyle(button).borderWidth,
      })),
    );
    assert.deepEqual(
      actions,
      ["Voice commands", "Radar palettes", "Choose theme", "Edit layout"].map((name) => ({
        name, iconOnly: true, border: "0px",
      })),
      id,
    );
    assert.equal((await page.$$("button.he-talk")).length, 1, id);
    assert.ok(await page.$eval("header .rd-summary", (summary) => {
      const parts = [summary, ...summary.querySelectorAll("b, em")];
      return summary.clientWidth > 0 && summary.scrollWidth <= summary.clientWidth &&
        parts.every((el) => {
          const style = getComputedStyle(el);
          return style.fontSize === "14px" && Number(style.fontWeight) >= 700;
        });
    }), id + " shows the full bold scan summary at desktop size");
    await page.click("button.he-talk");
    await page.waitForSelector(".he-speech .he-actions .yes", { visible: true });
    assert.match(await page.$eval(".he-speech", (el) => el.innerText), /Download English/);
    await page.keyboard.press("Escape");
    await page.waitForSelector(".he-speech", { hidden: true });
    assert.equal((await page.$$('[aria-label="Edit layout"]')).length, 1);
    await page.keyboard.press("e");
    await page.waitForSelector('[data-mode="edit"] #flexlayout-tabbutton-dock-Map svg', { visible: true });
    assert.equal(await page.$eval(".rd-templates .rt-map", (el) => el.innerHTML), diagrams.get(id).icon, id);
    await page.waitForSelector('[title="Add tab beside Map"]', { visible: true });
    assert.equal(await page.$(".rr-arrange, .rr-start"), null);
    await page.click(".rd-finish");
    await inUse(id);
    await page.waitForSelector(".rd-map");
    assert.equal(await page.evaluate(() => localStorage.getItem("hookecho-dock-active-v1:")), id);
    assert.ok(await canvas.evaluate((el) => el === document.querySelector("#hookecho")), id);
    if (id === "compare") {
      await page.click(tab("Charts"));
      const pin = await page.waitForSelector('[data-feature="Charts"] button ::-p-text(Pin location)', { visible: true });
      await pin.evaluate((el) => el.scrollIntoView({ block: "center" }));
      await page.waitForFunction((el) => {
        const r = el.getBoundingClientRect();
        return el.contains(document.elementFromPoint(r.x + r.width / 2, r.y + r.height / 2));
      }, {}, pin);
      await page.click(tab("Compare"));
      await page.waitForSelector('[data-control="Dual"] button[aria-pressed="true"]');
      const left = await targetPoint(page, "Change product in pane 1");
      const right = await targetPoint(page, "Change product in pane 2");
      assert.ok(left.x < right.x && left.y === right.y);
      await waitForPanes(2, "Velocity");
      const pair = scene();
      assert.deepEqual(
        pair.panes.map((p) => p.moment),
        ["Reflectivity", "Velocity"],
      );
      assert.equal(pair.time_mode, original.time_mode);
      assert.equal(pair.times[0], original.times[0]);
      for (const pane of pair.panes)
        for (const key of ["site", "lon", "lat", "zoom"]) assert.equal(pane[key], original.panes[0][key]);
      const linked = JSON.parse(Buffer.from(new URL(page.url()).hash.slice(7), "base64url")).workspace;
      assert.ok(linked.link_cameras && linked.link_times);
      await page.click(tab("Playback"));
      assert.equal((await page.$$('.rd-transport input[aria-label="Scan position"]')).length, 1);
      await page.click(tab("Compare"));
    } else assert.deepEqual(scene(), original, id + " changed the radar scene");
    await timeAction("Go live");
    const box = await map();
    console.log(id, box);
    if (id === "field") {
      assert.ok(await page.$('[data-feature="Field tools"]'));
      assert.ok(await page.$('[data-feature="Places"]'));
    }
    if (id === "station") {
      assert.ok(box.w > full.w * 0.76);
      const clock = await area(".rd-transport label b");
      const count = await area(".rd-transport label small");
      const track = await area(".rd-transport label input");
      assert.ok(Math.abs(clock.y - count.y) < 4 && track.x > clock.x && count.x > track.x, "Time and count flank the wide timeline");
      await page.waitForSelector(".rd-tools button", { visible: true });
      await page.click(tab("Products"));
    }
    await shot("template-" + id);
    assert.ok(box.w * box.h >= (id === "watch" ? 0.49 : 0.59) * full.w * full.h, id + " must prioritize the radar");
    assert.equal(await page.$eval(".rd-logo", (el) => el.textContent.trim()), "HOOKECHO");
    assert.ok(await page.$eval(".rd-logo img", (img) => img.naturalWidth > 0));
    await page.click('[title="Expand radar"]');
    await wait();
    const expanded = await map();
    assert.ok(expanded.w >= full.w - 2 && expanded.h >= full.h - 57, id);
    await checkTools(false);
    await timeAction("Go live");
    await page.click('[title="Show panels"]');
    await wait();
    assert.deepEqual(await map(), box, id + " must restore the same splits");
    assert.ok(box.w >= 609 && box.h >= 399, id);
    if (id === "compare") {
      assert.ok(box.w >= full.w - 2 && box.h >= full.h * 0.75);
      // Both the canvas control and the FlexLayout control follow the active pane.
      for (const key of ["2D", "3D"]) {
        const control = '[data-control="' + key + '"] button';
        assert.equal(await page.$eval(control, (el) => el.textContent.trim()), key);
        assert.equal(await page.$(control + " svg"), null);
      }
      await clickTarget(page, "3D map");
      await page.waitForSelector('[data-control="3D"] button[aria-pressed="true"]');
      await page.waitForSelector(".rd-camera-grip", { visible: true });
      assert.equal(await page.$('.rd-region[data-panel="3D controls"]'), null);
      assert.deepEqual(await map(), box, "3D must keep both linked panes at full size");
      await page.click('[data-control="2D"] button');
      await page.waitForSelector('[data-control="2D"] button[aria-pressed="true"]');
      await page.waitForSelector(".rd-camera-grip", { hidden: true });
      await page.waitForFunction(() => {
        const map = document.querySelector('.rd-map').getBoundingClientRect();
        const canvas = document.querySelector('#hookecho');
        return Math.abs(canvas.width - map.width * devicePixelRatio) < 2 &&
          Math.abs(canvas.height - map.height * devicePixelRatio) < 2;
      });
      await wait();
      await clickTarget(page, "Change product in pane 2");
      await clickTarget(page, "Use CC in this pane");
      await waitForPanes(2, "CorrelationCoefficient");
      assert.equal(scene().panes[0].moment, "Reflectivity");
      await clickTarget(page, "Change product in pane 1");
      await clickTarget(page, "Use REF in this pane");
      await page.click('[data-control="Pin"] button');
      await page.waitForSelector('[data-control="Pin"] button[aria-pressed="true"]');
      await targetPoint(page, "Cancel pin");
      // Move off the station marker and let egui hit-test the pane after
      // crossing from the React toolbar before sending a single click.
      const point = await targetPoint(page, "Analysis map 1");
      await page.mouse.move(point.x + 70, point.y - 45);
      const pass = await page.evaluate(() => globalThis.__hookechoUiTargets.pass);
      await page.waitForFunction((before) => {
        const { pass, controls } = globalThis.__hookechoUiTargets;
        return pass !== before && controls["Cancel pin"] && controls["Analysis map 1"];
      }, {}, pass);
      await page.mouse.down();
      await page.mouse.up();
      await targetPoint(page, "Clear pinned readings");
      await page.click('[data-control="Radar"] button');
      await page.waitForSelector('[data-control="Radar"] button[aria-pressed="true"]');
      await waitForPanes(1);
      assert.deepEqual(scene(), original, "Compare must respect a manual return to Radar");

      // The pin changes from a grid reading to a toolbar action in Radar.
      await page.setViewport({ width: 820, height: 670, deviceScaleFactor: 1.25 });
      await page.waitForSelector(".rd-feature .rd-pin", { visible: true });
      await wait();
      assert.ok(
        await page.$eval('[data-feature="Compare"]', (el) => {
          const panel = el.parentElement;
          return panel.scrollHeight <= panel.clientHeight && panel.scrollWidth <= panel.clientWidth;
        }),
        "Compare must keep the pin and view controls accessible together",
      );
      await page.click(".rd-feature .rd-pin");
      await page.waitForSelector(".rd-pin", { hidden: true });

      // Temporarily using the mobile UI must not count as entering Compare again.
      await page.setViewport({ width: 760, height: 580, deviceScaleFactor: 1.25 });
      await page.waitForSelector(".rd-layout", { visible: true });
      await page.setViewport({ width: 1468, height: 950, deviceScaleFactor: 1.25 });
      await inUse(id);
      assert.ok(await page.$('[data-control="Radar"] button[aria-pressed="true"]'));
      // A visible layout can still be waiting for its ResizeObserver to
      // restore the canvas after crossing the mobile breakpoint.
      await page.waitForFunction(({ w, h }) => {
        const rect = document.querySelector("#hookecho").getBoundingClientRect();
        return rect.width === w && rect.height === h;
      }, { timeout: 5000 }, box);
      assert.deepEqual(await map(), box);
    }
    const tabs = await page.$$eval(".flexlayout__tab_button",els=>els.map(el=>el.id));
    assert.equal(new Set(tabs).size,tabs.length);
    maps.add(JSON.stringify(tabs));
    assert.ok(await page.$(tab(id==="replay"?"History":"Playback")));
    await checkTools(tabs.includes(tab("Tools").slice(1)));
    assert.equal(
      await page.evaluate(() => document.elementFromPoint(innerWidth / 2, innerHeight / 2)?.id),
      "hookecho",
    );
    assert.equal(await page.evaluate(() => document.documentElement.scrollWidth), 1468);
    assert.equal(
      await page.evaluate(() =>
        document.querySelector(".rd-workspace header").textContent.includes("stacked"),
      ),
      false,
    );
  }
  assert.equal(maps.size, 10);
  await edit();
  await page.click('[data-add="Layers"]');
  await page.hover('[data-side="right"]');
  await page.waitForSelector(".rd-preview");
  await page.click('[data-side="right"]');
  await page.waitForSelector(tab("Layers"));
  await undo();
  await page.waitForSelector(tab("Layers"),{hidden:true});
  await redo();
  await page.waitForSelector(tab("Layers"));
  await page.click(".rd-cancel");
  await inUse("wide");
  assert.equal(await page.$(tab("Layers")),null);
  await edit();
  await page.setViewport({ width: 830, height: 650, deviceScaleFactor: 1.25 });
  await wait();
  assert.ok(await page.$eval(".rd-done", (el) => el.getBoundingClientRect().right <= innerWidth));
  await gallery();
  await page.click(".rt-previews");
  await page.waitForSelector(".rt-grid");
  await shot("templates-small");
  await page.click('[aria-label="Enlarge Storm column"]');
  await page.waitForSelector(".rt-preview[open]");
  await page.click(".rt-use");
  await inUse("volume");
  assert.ok((await map()).w >= 520);
  await page.setViewport({ width: 760, height: 580, deviceScaleFactor: 1.25 });
  await page.waitForSelector(".rd-layout", { visible: true });
  await page.setViewport({ width: 1468, height: 950, deviceScaleFactor: 1.25 });
  await inUse("volume");
  await page.waitForSelector('[data-control="3D"] button');
  await gallery();
  await select("station");
  const station = await map();
  await slide(splitter, 79, 0);
  assert.deepEqual(await map(), station, "normal use must keep panel sizes fixed");
  await page.click(tab("Tools"));
  await page.waitForSelector(".rd-tools button", { visible: true });
  await checkTools(true);
  await page.click(searchTools);
  await page.waitForSelector('dialog[aria-label="All tools"][open] input');
  await page.type(".rd-search input", "velocity");
  await page.waitForFunction(() => document.querySelector(".rd-results").innerText.includes("Velocity"));
  await page.keyboard.press("Escape");
  await page.waitForSelector(".rd-search", { hidden: true });
  assert.ok(await page.$eval(tab("Tools"), (el) => el.getAttribute("aria-selected") === "true"));
  await page.click(tab("Products"));
  for (const code of ["VEL", "REF"]) {
    const product = '[data-product="' + code + '"]';
    await page.waitForSelector(product, { visible: true });
    await page.click(product);
    await page.waitForSelector(product + '[aria-pressed="true"]');
  }
  await page.waitForSelector('.rd-transport button[title="Play loop"]:enabled');
  await page.click('.rd-transport button[title="Play loop"]');
  await page.waitForSelector('.rd-transport button[title="Pause loop"]');
  await page.click('.rd-transport button[title="Pause loop"]');
  // The editor has wider grips and a taller header. Compare like modes.
  await edit();
  await page.click(".rd-finish");
  await page.click(".rd-edit");
  await page.waitForSelector('[data-mode="edit"] .rd-float');
  await page.click('.rd-float[title="Float Products"]');
  await page.waitForSelector(".flexlayout__float_window [data-product]", { timeout: 5000 });
  await page.waitForFunction(
    () => document.elementFromPoint(innerWidth / 2, innerHeight / 2)?.id === "hookecho",
    { timeout: 3000 },
  );
  await page.keyboard.press("e");
  await inUse("station");
  await page.evaluate(() =>
    history.replaceState(null, "", "?dock=#goto=KDMX,-93.72,41.73,9,2022-03-05T23:25:00Z"),
  );
  await page.reload({ waitUntil: "domcontentloaded" });
  await inUse("station");
  await page.waitForSelector(".flexlayout__float_window [data-product]", { timeout: 5000 });
  await page.waitForFunction(
    () => document.elementFromPoint(innerWidth / 2, innerHeight / 2)?.id === "hookecho",
    { timeout: 3000 },
  );
  await page.click(".rd-edit");
  await page.click(".rd-inspector nav button:last-child");
  await page.click('[title="Reset Station console"]');
  await wait();
  assert.equal(await page.$(".flexlayout__float_window"), null);
  await page.select('[aria-label="Move Products"]', "drawer-right");
  await page.waitForSelector(".flexlayout__border_button", { timeout: 3500 });
  await page.click(".rd-finish");
  await inUse("station");
  await page.click(".flexlayout__border_button");
  await page.waitForSelector("[data-product]", { visible: true, timeout: 3500 });
  await page.click(".flexlayout__border_button");
  await page.waitForSelector("[data-product]", { hidden: true, timeout: 3500 });
  await page.click(".rd-edit");
  await page.click(".rd-inspector nav button:last-child");
  await page.click('[title="Reset Station console"]');
  await wait();
  const editingStation = await map();
  await slide(splitter, 79, 0);
  const editingResized = await map();
  assert.ok(editingResized.x > editingStation.x + 50);
  await page.click(".rd-finish");
  await inUse("station");
  const resized = await map();
  assert.ok(resized.x > station.x + 50);
  await gallery();
  await select("watch");
  await gallery();
  await select("station");
  assert.deepEqual(await map(), resized);
  await edit();
  await page.click(".rd-inspector nav button:last-child");
  await page.click('[title="Reset Station console"]');
  await wait();
  assert.deepEqual(await map(), editingStation);
  await undo();
  await wait();
  assert.deepEqual(await map(), editingResized);
  await page.click(".rd-finish");
  await inUse("station");
  // A fresh launch without the explicit dock URL should also use this template.
  await page.evaluate(() => history.replaceState(null, "", location.pathname + location.hash));
  await page.reload({ waitUntil: "domcontentloaded" });
  await inUse("station");
  await wait();
  assert.deepEqual(await map(), resized);
  await edit();
  // A failed write must not discard edits on the next template switch.
  await page.evaluate(() => {
    const original = Storage.prototype.setItem;
    Storage.prototype.setItem = function (key, value) {
      if (/^hookecho-(template|dock)-/.test(key)) throw new DOMException("Full", "QuotaExceededError");
      return original.call(this, key, value);
    };
  });
  await slide(splitter, 60, 0);
  const temporary = await map();
  assert.ok(temporary.x > editingResized.x + 30);
  await page.click(".rd-finish");
  await inUse("station");
  const sessionMap = await map();
  assert.ok(sessionMap.x > resized.x + 30);
  await page.waitForFunction(() =>
    document.querySelector(".rd-workspace header").textContent.includes("session only"),
  );
  await gallery();
  await select("watch");
  await gallery();
  await select("station");
  assert.deepEqual(await map(), sessionMap, "keep session edits when storage is full");
  await gallery();
  await page.click(".rt-my-dock");
  await wait();
  assert.ok((await map()).x < 2);
  await gallery();
  await page.click(".rt-full-map");
  await page.waitForSelector(".rr-logo");
  await wait();
  assert.deepEqual(await map(), full);
  // Full map should still launch Inset with a remembered template on disk.
  assert.ok(!new URL(page.url()).searchParams.has("dock"));
  await page.reload({ waitUntil: "domcontentloaded" });
  await page.waitForSelector(".rr-logo");
  await targetPoint(page, "Radar color scale");
  assert.equal(await page.$(".rd-layout"), null);
  assert.deepEqual(await map(), full);
  await page.click(".rr-bar [aria-haspopup]");
  await page.waitForSelector('[data-target="Dock panels"]');
  await page.click('[data-target="Dock panels"]');
  await inUse("station");
  await wait();
  assert.deepEqual(await map(), resized);

  // A different saved radar profile owns separate templates. A malformed
  // split should fall back to its own factory tree, leaving Inset alone.
  await page.evaluate(() => {
    const settings = JSON.parse(localStorage.getItem("hookecho-settings"));
    settings.radar_layout = {
      version: 1,
      active: "Studio",
      saved: { Studio: { legend: { scale: 1.1, at: [0, 0.5] } } },
    };
    localStorage.setItem("hookecho-settings", JSON.stringify(settings));
    localStorage.setItem("hookecho-dock-active-v1:Studio", "station");
    localStorage.setItem("hookecho-template-v1:station:Studio", '{"type":"row","children":[]}');
  });
  await page.reload({ waitUntil: "domcontentloaded" });
  await inUse("station");
  await wait();
  assert.deepEqual(await map(), station);
  await gallery();
  await select("replay");
  assert.deepEqual(
    await page.evaluate(() =>
      ["", "Studio"].map((key) => localStorage.getItem("hookecho-dock-active-v1:" + key)),
    ),
    ["station", "replay"],
  );
  await gallery();
  await page.click(".rt-full-map");
  await page.waitForSelector(".rr-logo");
  await page.reload({ waitUntil: "domcontentloaded" });
  await page.waitForSelector(".rr-logo");
  await targetPoint(page, "Radar color scale");
  assert.equal(await page.$(".rd-layout"), null);
  await page.click(".rr-bar [aria-haspopup]");
  await page.waitForSelector('[data-target="Radar templates"]');
  await page.click('[data-target="Radar templates"]');
  await page.waitForSelector(".rt-dialog[open]");
  await select("volume");
  await gallery();
  await select("volume");
  await page.click(tab("Playback"));
  await page.waitForSelector(".rd-transport button", { visible: true });
  // Warning desk groups Station behind Playback. Return directly to live
  // from the header, including while the archive animation is running.
  // Start a fresh replay document even if the previous URL already used ?dock.
  await page.evaluate(() =>
    history.replaceState(null, "", "?dock=#goto=KDMX,-93.72,41.73,9,2022-03-05T23:25:00Z"),
  );
  await page.reload({ waitUntil: "domcontentloaded" });
  await inUse("volume");
  await gallery();
  await select("watch");
  await page.waitForSelector('.rd-transport [title="Play loop"]:enabled');
  await page.click(tab("Products"));
  await page.waitForSelector("header .rd-live", { visible: true });
  await timeAction("Go live");
  await page.click(tab("Playback"));
  await page.waitForSelector("header .rd-live", { visible: true });
  assert.equal(await page.$(".rd-transport .rd-live"), null);
  await page.waitForSelector('.rd-transport [title="Play loop"]:enabled');
  const loopButton = '.rd-transport [data-control="Loop"] button';
  const play = await area(loopButton);
  assert.equal(play.w, play.h, "Playback should keep a circular target");
  assert.ok(
    await page.$eval(
      loopButton,
      (button) => parseFloat(getComputedStyle(button).borderTopLeftRadius) >= button.offsetHeight / 2,
    ),
  );
  await page.click('.rd-transport [title="Play loop"]');
  await page.waitForSelector('.rd-transport [title="Pause loop"]');
  assert.deepEqual(await area(loopButton), play, "Play and Pause must share the same hit area");
  await timeAction("Go live");
  assert.equal(scene().time_mode, "exact");
  const beforeLive = scene().panes[0];
  const box = await map();
  await page.click("header .rd-live");
  await waitForMode("live");
  await page.waitForSelector('.rd-transport [title="Play loop"]');
  await inUse("watch");
  assert.deepEqual(await map(), box);
  const afterLive = scene();
  assert.deepEqual(afterLive.times, [null]);
  for (const key of ["site", "lon", "lat", "zoom", "moment"])
    assert.equal(afterLive.panes[0][key], beforeLive[key], key);
  // Live mode is independent of animation and freshness. Opening the
  // picker should not leave live mode until a storm is selected.
  const openStorm = async () => {
    const panel = '.rd-region[data-panel="Replay panel"]';
    await page.waitForSelector(panel, { visible: true });
    const storm = "Replay Rolling Fork, 2023";
    // The picker moves from the map into a newly measured dock. Wait for the
    // canvas to process the new position before pressing the storm row.
    await targetPoint(page, storm);
    await page.evaluate(() => new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(done))));
    const point = await targetPoint(page, storm);
    const slot = await area(panel);
    assert.ok(point.x > slot.x && point.x < slot.x + slot.w &&
      point.y > slot.y && point.y < slot.y + slot.h, "Storm selection must land inside the dock");
    await page.mouse.click(point.x, point.y, { delay: 50 });
    await page.waitForSelector(panel, { hidden: true, timeout: 5000 });
    await wait();
  };
  const archive = 'header .rd-live[aria-expanded="false"]';
  await page.waitForSelector(archive);
  assert.equal(await page.$eval(archive, (el) => el.textContent), "Go to archive");
  await page.click(archive);
  await targetPoint(page, "Search storms");
  assert.equal(scene().time_mode, "live");
  await page.keyboard.press("Escape");
  await page.waitForSelector(archive);
  await page.click(tab("Products"));
  await page.waitForSelector("header .rd-live");
  assert.equal(await page.$eval("header .rd-live", (el) => el.textContent), "Go to archive");
  await page.click("header .rd-live");
  await targetPoint(page, "Search storms");
  await wait();
  await openStorm();
  await page.waitForFunction(() => document.querySelector("header .rd-live")?.textContent === "Go live");
  await page.click(tab("Playback"));
  await page.waitForSelector("header .rd-live", { visible: true });
  await timeAction("Go live");

  // Exercise both actions in each template, including the original Storm
  // structure tab selection (Station visible, Playback behind Scale).
  for (const id of ids) {
    console.log("Live and archive", id);
    await gallery();
    await select(id);
    if (id === "volume") await page.click(tab("Scale"));
    // The narrow sidebar needs room for the full archive label below the scrubber.
    if (id === "station") {
      await page.setViewport({ width: 830, height: 650, deviceScaleFactor: 1.25 });
      await inUse(id);
    }
    const bounds = await map();
    const goLive = await timeAction("Go live");
    const liveColor = await goLive.evaluate((button) => getComputedStyle(button).color);
    await goLive.click();
    await waitForMode("live");
    const openArchive = await timeAction("Go to archive");
    const archiveColor = await openArchive.evaluate(async (button) => {
      // The same button transitions from the amber replay date to the red archive action.
      await Promise.all(button.getAnimations().map((animation) => animation.finished));
      return getComputedStyle(button).color;
    });
    assert.equal(archiveColor, "rgb(255, 69, 69)", id);
    assert.notEqual(liveColor, archiveColor, id);
    await openArchive.click();
    await targetPoint(page, "Search storms");
    await wait();
    assert.equal(scene().time_mode, "live", id);
    await openStorm();
    await timeAction("Go live");
    await inUse(id);
    await waitForMode("exact");
    assert.deepEqual(await map(), bounds, id);
    if (id === "station") await page.setViewport({ width: 1468, height: 950, deviceScaleFactor: 1.25 });
  }

  // A resized legacy layout belongs to the user. Keep its splits and
  // existing Quad view, and make the new factory layout available via Reset.
  await seedOldCompare("Studio", 22);
  await gallery();
  await select("compare");
  const custom = await map();
  assert.ok(custom.x > full.w * 0.2 && custom.w < full.w * 0.6);
  await page.click(tab("Views"));
  await page.waitForSelector('[data-control="Quad"] button', { visible: true });
  await page.click('[data-control="Quad"] button');
  await targetPoint(page, "Analysis map 4");
  await gallery();
  await select("focus");
  await gallery();
  await select("compare");
  await targetPoint(page, "Analysis map 4");
  assert.deepEqual(await map(), custom);
  await edit();
  const editingCustom = await map();
  await page.click(".rd-inspector nav button:last-child");
  await page.click('[title="Reset Linked radar"]');
  await wait();
  assert.ok((await map()).w >= full.w - (await area(".rd-inspector")).w - 2);
  await undo();
  await wait();
  assert.deepEqual(await map(), editingCustom);
  await page.click(".rd-finish");
  await inUse("compare");
  assert.deepEqual(await map(), custom);
  assert.deepEqual(errors, []);
  console.log("All ten templates passed");
} catch (error) {
  console.error(error, errors);
  if (process.env.HOOKECHO_LAYOUT_OUTPUT)
    await page
      .screenshot({ path: process.env.HOOKECHO_LAYOUT_OUTPUT + "/template-failure.png" })
      .catch(() => {});
  throw error;
} finally {
  await browser.close();
}
