---
title: Install
description: Download HookEcho for Windows, macOS, Linux or Android — or run it in the browser with nothing to install.
order: 3
---

[Open the web viewer](https://app.hookecho.io/) to try radar immediately. For an installed copy, use the [download page](/download/) or the [latest published GitHub release](https://github.com/d4vid87/hookecho/releases/latest). Choose the file for your operating system and check its name against `SHA256SUMS` from the same release. Older builds are superseded.

## Check a download

Compute the file’s SHA-256 digest and compare it with the matching line in `SHA256SUMS`. For example, run `Get-FileHash .\HookEcho-setup-x86_64.exe -Algorithm SHA256` in PowerShell, `sha256sum HookEcho-x86_64.AppImage` on Linux or `shasum -a 256 HookEcho-macos.zip` on macOS. If the values differ, discard that copy and download it again.

## Windows

Download **`HookEcho-setup-x86_64.exe`** and run it. If you manage machines and
want a scriptable install, **`HookEcho-x86_64.msi`** is the same app as an MSI.
There is also a portable **`hookecho-windows-x86_64.zip`** — unzip it and run
`hookecho.exe`, no installer involved.

## Linux

On x86-64 Linux with glibc 2.35 or newer, download **`HookEcho-x86_64.AppImage`**. In the download folder, run

```sh
chmod +x HookEcho-x86_64.AppImage
./HookEcho-x86_64.AppImage
```

On Debian or Ubuntu, **`HookEcho-amd64.deb`** adds the menu entry and icon. From the folder containing the package, run

```sh
sudo apt install ./HookEcho-amd64.deb
```

The repository also contains [packaging files](https://github.com/d4vid87/hookecho/tree/main/packaging) for people building their own packages.

## Android

On an arm64 device with Android 10 or newer, download **`HookEcho-arm64-v8a.apk`**. Open it on the device and follow the Android installation prompts. With a connected development device you can also run `adb install -r HookEcho-arm64-v8a.apk`. Choose the APK for direct installation. The AAB is for distribution.

See [On your phone](/docs/on-your-phone/) for mobile controls and background alerts.

## macOS (experimental)

Download **`HookEcho-macos.zip`**, extract the app and move it to Applications. The package uses ad-hoc signing and macOS may ask for confirmation. If you encounter a launch problem, [report the macOS version and exact message](https://github.com/d4vid87/hookecho/issues).

To build from the repository with Homebrew, run

```sh
brew install --HEAD d4vid87/hookecho/hookecho
```

## Docker

Use the following commands for a local instance on port 8080.

```sh
docker pull ghcr.io/d4vid87/hookecho:latest
docker run -d -p 127.0.0.1:8080:8080 \
  -v ~/.config/hookecho:/root/.config/hookecho \
  -v hookecho-cache:/root/.cache/hookecho \
  ghcr.io/d4vid87/hookecho:latest
```

Open `http://127.0.0.1:8080` on the same machine. The settings and cache mounts
persist between container updates. For an exact build, use the
`ghcr.io/d4vid87/hookecho:sha-<commit>` tag listed in its release notes.

## From source

Install Git and a [Rust toolchain](https://rustup.rs/) first. Then clone the repository
and run the viewer from its root.

```sh
git clone https://github.com/d4vid87/hookecho.git
cd hookecho
cargo run --release
```

On Linux, install the ALSA, Wayland and GTK development headers before running Cargo. For Android builds, see the [NDK and cargo-ndk instructions](https://github.com/d4vid87/hookecho/blob/main/android/README.md).

## Update an existing installation

Download the new build for the same platform from the [download page](/download/).
Close HookEcho before running an installer or replacing a portable build. On
Android, install the new APK over the existing app. Uninstalling first can remove
app data.

After opening the update, check your saved places and alert settings. If something
fails, include the build version and operating system in a
[bug report](https://github.com/d4vid87/hookecho/issues/new).

## Next step

[Open your first radar](/docs/getting-started/) or check
[installation and loading problems](/docs/troubleshooting/).
