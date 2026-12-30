export const collections = [
  "Getting equipped",
  "Radar school",
  "Field tools",
  "Support",
];
export const collection = (order: number) =>
  collections[order <= 4 ? 0 : order <= 7 ? 1 : order <= 9 ? 2 : 3];
export const number = (n: number) => String(n).padStart(2, "0");
export const replay =
  "https://app.hookecho.io/#goto=KTLX,-97.484,35.356,10.5,2013-05-20T20:25:11Z";
export const actions: Record<string, [string, string]> = {
  "": ["Begin with radar", "/docs/getting-started/"],
  "getting-started": ["Launch setup", "https://app.hookecho.io/?setup"],
  install: ["Browse downloads", "/download/"],
  "in-your-browser": ["Launch web app", "https://app.hookecho.io/"],
  "on-your-phone": ["Set up my screen", "https://app.hookecho.io/?setup"],
  "reading-the-radar": ["Try a real scan", replay],
  "radar-and-analyst": ["Explore the map", "https://app.hookecho.io/"],
  "storm-analysis": ["Replay this storm", replay],
  "forecast-tools": ["Open workspace", "https://app.hookecho.io/"],
  "alerts-and-notifications": ["View alerts", "/alerts/"],
  troubleshooting: ["Try Lite", "https://app.hookecho.io/lite/"],
  faq: ["Explore glossary", "/glossary/"],
};

// Keep incoming links from older versions of the guides working.
export const redirects: Record<string, string[][]> = {
  "alerts-and-notifications": [
    ["finding-the-warning-that-affects-you"],
    ["when-the-warning-tone-plays"],
    ["keep-the-radar-visible-under-warnings", "reading-storm-tracks"],
    [
      "notification-delivery",
      "on-your-phone",
      "on-a-machine-you-leave-running",
    ],
    ["check-your-setup"],
  ],
  faq: [
    ["questions"],
    ["things-that-look-broken"],
    ["glossary"],
    ["still-stuck"],
  ],
  "forecast-tools": [
    ["find-a-two-hour-window"],
    ["check-for-hazards-along-a-route"],
    ["follow-one-developing-storm"],
    ["compare-the-atmosphere-around-the-storm"],
    ["see-how-much-forecasts-vary"],
  ],
  "getting-started": [
    ["open-your-first-radar"],
    ["change-the-interface"],
    ["check-a-location-for-warnings"],
    ["watch-a-storm", "choose-your-next-view"],
    ["replay-something-that-already-happened", "next"],
  ],
  "in-your-browser": [
    ["what-you-can-do"],
    ["on-an-old-machine"],
    ["whats-different"],
    ["putting-a-radar-on-your-own-page"],
  ],
  install: [
    ["check-a-download"],
    ["windows"],
    ["linux"],
    ["android"],
    ["macos-experimental"],
    ["docker"],
    ["from-source"],
    ["update-an-existing-installation", "next-step"],
  ],
  "on-your-phone": [
    ["getting-around"],
    ["set-up-a-place-before-you-leave"],
    ["inspect-a-storm"],
    ["notifications-with-the-app-closed"],
    ["keeping-it-fast"],
  ],
  "radar-and-analyst": [
    ["read-local-radar"],
    ["switch-between-2d-and-tilt", "change-the-map-and-radar-colors"],
    ["add-weather-layers"],
    ["draw-or-identify-a-location"],
    ["monitor-live-weather", "set-radar-playback"],
    ["see-the-national-picture"],
    ["compare-a-storm-in-analysis", "next"],
  ],
  "reading-the-radar": [
    ["start-with-rain"],
    ["compare-motion-in-velocity"],
    ["look-at-the-particles"],
    ["change-the-height-you-sample"],
    [
      "check-for-missing-observations",
      "learn-more-from-the-national-weather-service",
    ],
  ],
  "storm-analysis": [
    [],
    ["build-the-workspace", "compare-readings-at-one-point"],
    ["verify-the-scan"],
    ["investigate-rotation-and-debris"],
    ["examine-hail-and-vertical-structure"],
    ["add-warning-and-scan-context", "compare-the-surrounding-environment"],
  ],
  troubleshooting: [
    ["the-map-opens-but-radar-is-missing", "the-radar-is-showing-an-old-time"],
    ["warnings-or-boundaries-are-missing"],
    ["the-national-mosaic-or-a-layer-looks-empty", "the-spc-map-is-empty"],
    [
      "samsung-family-hub-radar-and-screen-timeout",
      "the-browser-app-is-blank-or-slow",
    ],
    ["notifications-are-not-arriving"],
    ["report-a-problem-we-can-reproduce"],
  ],
};
