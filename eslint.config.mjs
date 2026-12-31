import js from "@eslint/js";
import { defineConfig, globalIgnores } from "eslint/config";
import globals from "globals";

// Helpers installed on the page by each Puppeteer harness.
const pageHelpers = {
  "scripts/announce/check-replay.cjs": ["educationRadarTrace"],
  "scripts/web/alert-styles.mjs": ["testPane"],
  "scripts/web/family-hub.mjs": ["__hookechoUiTargets", "__hookechoMapTrace"],
  "scripts/web/freshness-app.mjs": ["measurement", "freshnessTrace"],
  "scripts/web/lightweight-viewer.mjs": ["readTestScene"],
  "scripts/web/map-motion.mjs": ["__motionGpuStats", "__motionInput", "__hookechoMapTrace"],
  "scripts/web/offline-weather.mjs": ["weatherHarness", "idbCallbacks"],
  "scripts/web/radar-motion-playback.mjs": ["motionInputs", "motionRadarTrace", "radarPaints", "__hookechoMapTrace"],
  "scripts/web/tropical-layers.mjs": ["scene"],
  "scripts/web/velocity-comparison.mjs": ["lastVelocityPaint"],
};

export default defineConfig([
  globalIgnores([
    "**/target/", "**/dist/", "**/.astro/", "android/**/build/", "android/.gradle/",
    "scripts/broadcast/vendor/", "web/voice/", "web/vendor/", "web/sw.js",
  ]),
  js.configs.recommended,
  {
    rules: {
      "no-empty": ["error", { allowEmptyCatch: true }],
      "no-unused-vars": ["error", { caughtErrors: "none", ignoreRestSiblings: true }],
    },
  },
  {
    files: ["**/*.mjs"],
    ignores: ["services/web-push/{worker,warnings,mobile,areas,fcm}.mjs"],
    languageOptions: { globals: globals.nodeBuiltin },
  },
  {
    files: ["**/*.cjs"],
    languageOptions: { globals: globals.node },
  },
  {
    // Browser automation scripts also run callbacks in the page context.
    files: [
      "scripts/web/**/*.mjs", "scripts/broadcast/*.mjs", "scripts/shots/*.cjs", "site/scripts/*.mjs",
      "scripts/announce/check-replay.cjs", "scripts/checks/site-media.cjs",
      "services/incidents/*.js", "services/web-push/mobile-site/app.js", "site/public/replay-card.js", "site/src/**/*.js",
      "web/*.js", "web/lite/**/*.js",
    ],
    ignores: ["web/sw.src.js", "web/*-worker.js"],
    languageOptions: { globals: globals.browser },
  },
  {
    files: ["web/sw.src.js"],
    languageOptions: { globals: { __SHELL__: "readonly", __PAGE_ASSETS__: "readonly", __VERSION__: "readonly" } },
  },
  {
    files: ["site/src/landing/intro.js"],
    languageOptions: { globals: { HOOKECHO: "readonly" } },
  },
  {
    files: ["site/src/landing/noise.js"],
    languageOptions: { sourceType: "script" },
  },
  ...Object.entries(pageHelpers).map(([file, names]) => ({
    files: [file],
    languageOptions: { globals: Object.fromEntries(names.map(name => [name, "readonly"])) },
  })),
  {
    files: ["web/*-worker.js"],
    languageOptions: { globals: globals.worker },
  },
  {
    files: ["web/sw.src.js", "web/_worker.js/*.js", "site/public/_worker.js", "services/web-push/mobile-site/sw.js", "services/web-push/{worker,warnings,mobile,areas,fcm}.mjs"],
    languageOptions: { globals: globals.serviceworker },
  },
]);
