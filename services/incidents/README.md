# HookEcho field reports and project program output

Run this service separately from the radar image origin. It listens on loopback and uses its own SQLite database and disk quota. Submit accepts JPEG, PNG, MP4 and WebM. The editor sees re-encoded previews. Approved pages and media have a stable URL and use `Cache-Control: private, no-store` so withdrawal takes effect on the next request.

## Local rehearsal

Run the service with Python 3.11 or later, FFmpeg, FFprobe and Linux `prlimit`. Set `HOOKECHO_REPORTS_DIRECTORY` to a private state directory and supply distinct random strings of at least 32 characters in `HOOKECHO_REPORTS_RATE_KEY` and `HOOKECHO_REPORTS_EDITOR_TOKEN`. Start with `HOOKECHO_REPORTS_INTAKE=1` and `python3 -B services/incidents/server.py`. The default URL is `http://127.0.0.1:8089`. Open `/submit` for public intake and `/editor` for the review queue. The editor token stays in the current form and travels in an authorization header. Change `HOOKECHO_REPORTS_INTAKE` to `0` and restart to pause public intake.

Run `python3 -B -m unittest discover -s services/incidents -v` to check review, re-encoding, metadata removal, evidence ordering, referral to radar, rate limits, correction and withdrawal. The verified photos and clips are muted and carry the submitted visual description. The editor must review that description and confirm publication consent before approval.

## Existing hosting

The project deploys the [reports origin](https://reports.hookecho.io/) and [hosted OBS program](https://reports.hookecho.io/program) on a separate tunnel. Build the reports container from the repository root.

```sh
docker build -f services/incidents/Dockerfile -t hookecho-incidents .
docker run -d --name hookecho-reports --restart unless-stopped \
  --read-only --cap-drop ALL --security-opt no-new-privileges \
  --memory 512m --cpus 2 --pids-limit 64 \
  --tmpfs /tmp:size=120m,mode=0700,uid=1000,gid=1000,noexec,nosuid,nodev \
  --mount "type=bind,source=$REPORTS_STATE,target=/state" \
  --env-file "$REPORTS_ENV" --publish 127.0.0.1:8089:8089 hookecho-incidents
```

Set `REPORTS_STATE` to a private persistent directory writable by UID 1000. Set `REPORTS_ENV` to a mode-600 file with the deployment's rate key, editor token, origin and intake switch. Recreate the container with the same state directory when updating the image or environment. Keep that directory and the environment file outside the checkout.

Run as a dedicated unprivileged service user on the existing origin machine. Give it a private writable state directory, a private temporary directory, and read-only access to the checkout. Apply a separate process resource limit and mount quota. Add a Cloudflare Tunnel hostname for the loopback listener. Set `HOOKECHO_REPORTS_ORIGIN` to its precise HTTPS public origin and `HOOKECHO_REPORTS_CF_PROXY=1` once the tunnel is the sole public route. Disable CDN caching for report and media URLs. Use the tunnel's existing edge controls to limit traffic to upload and editor routes. Enable public intake after confirming the authorization check, quota handling, deletion on withdrawal and the editor's availability.

Share `/incident/<slug>` for the text timeline or `/report/<number>` for individual evidence. Add official-source links in the editor. Current bulletins can change at the issuing office. The incident page links to that office and identifies the expiration on the published bulletin.

## OBS

In desktop HookEcho, open Display settings and **Broadcast output → OBS program and rundown**. Copy the loopback URL into an OBS Browser Source. Add the map preview to the rundown and choose **Stage**. When OBS renders the staged radar, choose **Take live**. The same controls accept a saved forecast card and a credited, permitted camera. The camera appears over radar when it delivers new frames and falls back to radar when it stalls. The rundown is saved locally. OBS reads the last taken scene when the service restarts.

For the project's hosted program, use **Copy program for hosted publication** after a successful local take. Paste the snapshot into the authorized editor and publish it. The hosted Browser Source URL ends in `/program`. It renders incoming scenes before replacing the current one. Hosted output requires the matching HookEcho app release. For a local build, set `HOOKECHO_PROGRAM_RENDERER` to the loopback URL serving the same web build before starting the desktop app.
