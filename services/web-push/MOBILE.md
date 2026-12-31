# HookEcho Android watch-area push

Each Android install can opt in independently. This service has its own Cloudflare Worker,
Durable Object, credentials and hostname. The web app's subscription registry is separate.

## Direct delivery with Firebase Cloud Messaging

Use **Push notifications → Enable HookEcho push** or **Switch to HookEcho**. Registration
is opt-in. The app requests notification permission and a Firebase token. A one-time challenge
sent through FCM must be received and acknowledged by the same installation within 90 seconds
before its device record switches from Chrome. Failed verification leaves Chrome active.
This avoids a second subscription. The daily sync and token rotation callback refresh the
registration. Warning messages use high priority, a maximum 90-second lifetime, and the
existing Android notification channels. The receiver validates the saved geometry revision,
looks up the place name locally and opens the radar at that place on tap.

### Provision the sender

* Register the exact package `io.hookecho.HookEcho` in Firebase and enable the FCM HTTP v1 API.
  Put the Android client configuration from `google-services.json` into the GitHub Actions
  secret `FIREBASE_ANDROID_JSON` and use the ignored `android/app/google-services.json`
  for local builds. The SDK initializes token registration only after opt-in. An audit build
  with a different application ID requires its own registration and matching sender restriction.
* Use a dedicated service account for sending messages in this project. Grant only the permission
  to send FCM messages. Keep its JSON in Cloudflare Worker secret `FCM_SERVICE_ACCOUNT`
  for `mobile.toml`. Never bundle it into the app, store it in GitHub or put it in logs.
  The Worker exchanges signed assertions for short-lived, messaging-only access tokens.
* Run the sender tests, build the signed APK and verify the permission prompt and token
  challenge on a phone. Press **Send push test**, return Home, then use `adb shell am kill`
  on the background package. Check for a fresh notification from `io.hookecho.HookEcho`.
  Android Force stop is different from ordinary process death. It can block delivery until
  the next launch. The device instrumentation test checks local rendering only.

## Chrome compatibility

Open **Warnings → Warning notifications → Push notifications** or **More → Places → Push notifications**.
Save the areas you want to monitor. Choose **Connect Chrome** and allow notifications for
the HookEcho site in Chrome. Keep Android notifications for Chrome enabled. Wait for the
connection test, then return to HookEcho to check the area count.

**Send push test** schedules a labeled message in 15 seconds with
a one-minute rate limit. It works without a saved area. With an area it checks a synthetic
polygon against the first saved area before sending.

The Android app syncs after saved-place writes and retries network errors with WorkManager.
The sender stores the push endpoint, browser encryption keys, owner digest, geometry, zone
codes and delivery state. Nicknames remain local. Up to 20 areas and 256 vertices per drawn
zone are supported. Saved coordinates and radii, or polygon vertices, go to Cloudflare. To map
NWS zone codes, the server queries api.weather.gov for the point at the center of each circle
or the first vertex of each drawn zone. A zone-only warning that touches another part of the
area can be missed. Circles use a local projection. Official polygons are tested for boundary
contact, containment and holes. A notification link opens the bulletin in HookEcho's web app.

**Disconnect** removes the subscription and service data when the request succeeds.
Removing the last place stops active checks. Chrome permission remains under Chrome's site
settings. An offline edit can take effect only after a successful sync. The server lease
expires 90 days after the last sync and the phone schedules daily renewal. Reinstalling
the app or clearing app data requires re-enrollment. Disconnect before uninstalling.
If Chrome site data is cleared, use **Reconnect Chrome**.
One Chrome profile can receive push for one installation. If a previous installation is
unavailable, the setup page offers a deliberate reset of this site's browser subscription.
This stops delivery to the old endpoint. Its server record expires on revocation or lease expiry.

## Delivery and limits

A Durable Object alarm requests the active NWS feed every 30 seconds while places exist.
The [NWS alerts service](https://www.weather.gov/documentation/services-web-alerts)
recommends waiting at least 30 seconds between requests. Published, effective and unexpired
actual warnings and emergencies are eligible. A push goes out as soon as the server finds
a match. Watches, advisories, tests, cancellations and superseded messages are excluded.
The sender limits notification lifetime to 90 seconds or the remaining event life, whichever
is shorter. Chrome sound and notification channels are independent of the app's local settings.
Neither NWS publishing nor Web Push guarantees immediate delivery. Keep official alerts enabled.

## Operations

Run the following from services/web-push with the existing Cloudflare account. This configuration
uses the [Cloudflare redirect compatibility flag](https://developers.cloudflare.com/workers/runtime-apis/request/)
for requests that must reject redirects.

```sh
npm ci --ignore-scripts
npm test
npx wrangler@4 deploy --config mobile.toml --dry-run
npx wrangler@4 deploy --config mobile.toml
```

WatchPush.kt pins the Worker origin. Keep the same HTTPS origin, Worker binding, Durable
Object name and VAPID keys across updates to preserve existing subscriptions. On a fresh
deployment, set VAPID_PUBLIC_KEY and VAPID_PRIVATE_KEY using the key procedure in README.md.
Store them as Worker secrets using `wrangler secret put` with `--config mobile.toml`.
The subject and NWS contact are in mobile.toml. No device list or manual provisioning is needed.

## Isolation and delivery

* Each Android installation creates a random 256-bit key in private storage excluded from backup.
  Requests use HTTPS. The database uses the SHA-256 digest as the owner ID. The Android key
  never goes to Chrome. Never log request bodies, links, browser endpoints or owner keys.
* Android sends a five-minute, single-use pairing digest and area geometry. The code passes
  in the URL fragment, which the setup page clears. Connecting requires a tap and Chrome
  permission. The server validates Chrome's endpoint and subscription keys, prevents endpoint
  reassignment and requires the push provider to accept a fixed connection test before
  activating delivery. Acceptance does not guarantee that Android displayed the notification.
* Each installation manages only its own test timer, status, areas and disconnection. The
  service rejects arbitrary message content, limits enrollment attempts and expires unfinished
  pairings. The test button allows one request per minute per installation.
* One shared feed check covers all active installations. The sender reads 32 devices per page,
  uses at most 40 warning sends, four tests and four zone lookups per alarm, and resumes bursts
  with delivery receipts on subsequent alarms. The Worker applies additional per-IP request
  limits by route. Up to 1,000 unfinished pairing attempts can be open at once. Monitor alarm
  latency, queue depth and Cloudflare quotas as traffic grows. The single object is a capacity
  limit and should be partitioned if fan-out regularly exceeds a poll interval.
