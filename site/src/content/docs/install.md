---
title: Install HookEcho
description: Choose a package for your device, verify the file and keep your places when you upgrade.
order: 2
---

## Verify a file

Choose your system in the package finder. You’ll find alternate installers and build options below. For a shared computer, you can also [use a browser](/docs/in-your-browser/) without installing software.

Find the filename in **SHA256SUMS** on the [matching release](https://github.com/d4vid87/hookecho/releases/latest). Run the command in the download folder, substituting your actual filename. Compare every character of the digest, ignoring letter case.

If the two values disagree, discard the file. Check the release number and download a fresh copy before you proceed.

## Windows setup

For a single x86-64 computer, open [HookEcho-setup-x86_64.exe](/download-file/HookEcho-setup-x86_64.exe) and follow the installer. Launch HookEcho from the installed shortcut.

For deployment through Windows management tools, choose [HookEcho-x86_64.msi](/download-file/HookEcho-x86_64.msi). For a portable copy, extract the entire contents of [hookecho-windows-x86_64.zip](/download-file/hookecho-windows-x86_64.zip) to a writable folder and open `hookecho.exe` there.

## Linux packages

On x86-64 with glibc 2.35 or later, download [HookEcho-x86_64.AppImage](/download-file/HookEcho-x86_64.AppImage). Grant execute permission once, then launch it from the same directory.

```sh
chmod +x HookEcho-x86_64.AppImage
./HookEcho-x86_64.AppImage
```

Prefer the system package manager on Debian or Ubuntu? Download [HookEcho-amd64.deb](/download-file/HookEcho-amd64.deb) and let apt resolve the dependencies.

```sh
sudo apt install ./HookEcho-amd64.deb
```

## Android setup

Use [HookEcho-arm64-v8a.apk](/download-file/HookEcho-arm64-v8a.apk) on a 64-bit ARM phone running Android 10 or later. Open the APK from Files. If Android prompts for permission to install from this source, restrict the permission to that app and revoke it afterward. An AAB is intended for store distribution.

With a connected development device that already authorizes adb, install or update using the following command.

```sh
adb install -r HookEcho-arm64-v8a.apk
```

## Mac preview

The experimental [HookEcho-macos.zip](/download-file/HookEcho-macos.zip) contains an ad hoc signed app. Extract the archive and move HookEcho into Applications. If macOS blocks launch, check your device’s software policy or switch to the [web app](https://app.hookecho.io/).

For a Homebrew build from the current development branch, use the following command. This branch can differ from the packaged release.

```sh
brew install --HEAD d4vid87/hookecho/hookecho
```

## Container

For a viewer accessible only from this machine, bind port 8080 to the loopback address. Keep the configuration directory and cache volume when replacing the container.

```sh
docker pull ghcr.io/d4vid87/hookecho:latest
docker run -d -p 127.0.0.1:8080:8080 \
  -v ~/.config/hookecho:/root/.config/hookecho \
  -v hookecho-cache:/root/.cache/hookecho \
  ghcr.io/d4vid87/hookecho:latest
```

Visit `http://127.0.0.1:8080` locally. To pin a build, replace `latest` in both commands with the release’s `sha-<commit>` tag.

## Build locally

Install Git and [Rust](https://rustup.rs/). Linux builds also need the development packages for ALSA, GTK and Wayland. Run these commands from a directory where you keep source code.

```sh
git clone https://github.com/d4vid87/hookecho.git
cd hookecho
cargo run --release
```

For an Android build, follow the project’s [NDK setup](https://github.com/d4vid87/hookecho/blob/main/android/README.md).

## Upgrades

Note your current version, close the viewer and fetch the [new package](/download/) for the same platform. Replace the portable folder or run the installer. On Android, install over the existing copy to preserve local data.

Reopen **Places** and check your alert choices. New here? [Set up a radar loop](/docs/getting-started/).
