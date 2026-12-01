import { bufferVault, bufferX, refreshBufferGrant } from "./buffer-x.mjs";
import { DFW_STATE_FILE, runDfwCampaign } from "./dfw-campaign.mjs";
import { dfwMarketingAllowed, gatherDfwWeather } from "./dfw-weather.mjs";
import { readEditorialState } from "./editorial.mjs";

const env = process.env;
const mode = process.argv[2];
if (!["dry", "observe", "live", "verify"].includes(mode)) throw new Error("Expected dry, observe, live or verify");
const connect = async () => bufferX({env, token: await refreshBufferGrant({env, vault: bufferVault(env)})});
if (mode === "verify") {
  await connect();
  console.log("Buffer verified the configured project X channel. No post was created.");
} else {
  const state = await readEditorialState(async (url, init) => {
    const response = await fetch(url, {...init, redirect: "error"});
    if (!response.ok) throw Object.assign(new Error(`Campaign state returned HTTP ${response.status}`), {status: response.status});
    return response.json();
  }, {
    headers: {authorization: `Bearer ${env.GITHUB_TOKEN}`, accept: "application/vnd.github+json",
      "user-agent": "HookEcho DFW promotion"},
  }, env.GITHUB_REPOSITORY || "d4vid87/hookecho");
  const result = await runDfwCampaign({
    mode, connect, clock: () => new Date(), gather: gatherDfwWeather,
    canMarket: kind => dfwMarketingAllowed(fetch, Date.now(), kind),
    load: () => state.read(DFW_STATE_FILE),
    save: value => state.write(DFW_STATE_FILE, value),
  });
  console.log(JSON.stringify(result, null, 2));
  if (!result.warningsAvailable || result.observationsAvailable === false ||
      result.deliveryFailures || result.reconciliationFailures) process.exitCode = 1;
}
