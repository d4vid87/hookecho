# Saved-place Web Push

Open **Controls → Find a location** in the HookEcho web app, choose **Edit** beside a saved place, and select **Notify me about this place**. The dialog previews a lock-screen warning and offers an unchecked nickname option. Selecting **Enable notifications** requests the browser’s permission. Use **Turn off for this place** to unsubscribe that point. Browser and device settings control delivery. On iOS and iPadOS, install HookEcho on the Home Screen and enable notifications from the installed app. Focus settings may silence delivery. [Apple Web Push documentation](https://developer.apple.com/documentation/usernotifications/sending-web-push-notifications-in-web-apps-and-browsers)

The sender checks the NWS active feed once a minute when subscriptions exist. It covers actual tornado and severe thunderstorm warnings with official polygons. Eligibility uses the saved point, including polygon boundaries and holes. Watch radius and county-only coverage do not trigger Web Push. The sender groups CAP replacements by references, preserves disjoint continuing parts, and sends a new message on first coverage, newly covered places, changed instructions, or higher official damage threat. The provider’s queue expires after 90 seconds at most and never extends past the bulletin’s event end or information expiry. The service worker confirms the referenced bulletin is still current before showing it. A tap opens that bulletin in HookEcho. [NWS alerts service](https://www.weather.gov/documentation/services-web-alerts)

The sender stores opted-in points’ exact coordinates, the subscription endpoint and encryption keys, and a hash of a browser-owned management token. It never sends your saved coordinates to NWS or stores nicknames. Filtering is performed inside the service, notifications are encrypted, and optional nicknames are added locally on the receiving device. Removing a saved place or turning off its alerts clears its local preference immediately and updates the sender when a connection is available. Turning off the last place removes the browser subscription and the service record. The sender also removes records after permanent provider failures or 90 days without a browser refresh. Clearing browser data or revoking operating-system permission while the app is closed may leave a service record until the browser reopens, the provider rejects the subscription, or the record expires.

## Local checks

From this directory, use Node.js 22.13 or later:

```sh
npm ci --ignore-scripts
npm test
npx wrangler@4 deploy --dry-run
```

Tests use synthetic NWS data and an intercepted push provider. For the page and offline shell, run `node --test web/web-push.test.mjs web/sw.test.mjs web/_worker.js/*.test.mjs scripts/web/shell-assets.test.mjs` from the repository root.

## Cloudflare setup

The production app’s Pages project, `hookecho`, calls a separate, private Worker. Deploy the sender only when ready to start a pilot. Keep the Worker’s public routes and preview URLs disabled. Each invocation makes up to one NWS request and 40 delivery attempts. A Durable Object alarm continues pending deliveries after one second and refreshes snapshots older than a minute. This keeps each invocation within the Workers Free subrequest limit. A single Durable Object supports up to 1,200 browser subscriptions and 20 places per browser. [Cloudflare Workers limits](https://developers.cloudflare.com/workers/platform/limits/)

1. Generate a persistent VAPID key pair on a trusted machine. This prints the public key first and the private key second. Keep the private key out of logs and source control.

   ```sh
   node --input-type=module <<'JS'
   const keys = await crypto.subtle.generateKey({ name: 'ECDSA', namedCurve: 'P-256' }, true, ['sign', 'verify']);
   console.log(Buffer.from(await crypto.subtle.exportKey('raw', keys.publicKey)).toString('base64url'));
   console.log((await crypto.subtle.exportKey('jwk', keys.privateKey)).d);
   JS
   ```

2. From this directory, deploy through Wrangler with the included SQLite migration and cron configuration. Set Worker secrets `VAPID_PUBLIC_KEY`, `VAPID_PRIVATE_KEY`, `VAPID_SUBJECT` (a `mailto:` contact), and `NWS_USER_AGENT` (an app name and contact). The Worker serves an unavailable configuration until all four are set. Keep the same VAPID key pair across deploys. Key rotation requires visitors to subscribe again.

   ```sh
   npx wrangler@4 deploy
   npx wrangler@4 secret put VAPID_PUBLIC_KEY
   npx wrangler@4 secret put VAPID_PRIVATE_KEY
   npx wrangler@4 secret put VAPID_SUBJECT
   npx wrangler@4 secret put NWS_USER_AGENT
   ```

3. In the `hookecho` Pages project’s production settings, add a **Service binding** named `HOOK_ECHO_PUSH`, pointing to `hookecho-web-push`. Redeploy the Pages build. Bind a separate sender and registry for any test environment that needs it. Pages serves the feature as unavailable when the binding is absent. [Cloudflare Pages service bindings](https://developers.cloudflare.com/pages/functions/bindings/#service-bindings)
4. Before broad rollout, verify Chromium and Firefox and an installed iPhone or iPad Home Screen app against a separately authorized, controlled test sender. Test refusal and revocation, a browser that closes, an offline device that returns after expiry, nickname visibility, one delivery per update, and the bulletin link after cancellation. Watch Cron errors and subscription capacity during the pilot.

Web Push delivery depends on the browser, push provider, live warning feed and the device’s connection and settings. Keep official warning services enabled.
