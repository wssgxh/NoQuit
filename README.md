# NoQuit

A macOS menu bar app, written in Rust, that stops you from quitting apps by accidentally pressing ⌘Q.

When you press ⌘Q, a progress ring appears in the middle of the screen. **The app only quits once the ring fills up** (2 seconds by default). Let go early and nothing happens. If you keep holding, NoQuit quits one app per full ring, always the frontmost one at that moment.

<p align="center"><img src="assets/demo.gif" width="720" alt="A short press of ⌘Q is cancelled; holding it until the ring fills quits Calculator"></p>

## Features

- Works in every app. Only a plain ⌘Q is intercepted; ⌘⇧Q (log out), ⌃⌘Q (lock screen) and other combinations are left alone
- Frosted-glass HUD with a progress ring and the name of the app about to quit
- Keep holding to quit several apps in a row, one per ring
- Excluded apps: ⌘Q works normally in the apps you choose
- Menu bar menu: hold duration (1 / 1.5 / 2 / 3 / 5 seconds), animation and beep toggles, animation preview, launch at login
- No Dock icon, not shown in ⌘Tab

## Quick Start

1. Download `NoQuit-<version>.zip` from the [latest release](https://github.com/wssgxh/NoQuit/releases/latest), unzip it and move `NoQuit.app` to `/Applications`.
2. Open NoQuit. When asked, turn on NoQuit in **System Settings → Privacy & Security → Accessibility**. A "NoQuit is ready" message appears once access is granted.
3. Press and hold ⌘Q in any app. The app quits when the ring is full; let go early to cancel.

Use the NoQuit icon in the menu bar to change the hold duration, exclude apps or turn on **Launch at Login**.

## Install

### Download

1. Download `NoQuit-<version>.zip` from the [latest release](https://github.com/wssgxh/NoQuit/releases/latest), unzip it and move `NoQuit.app` to `/Applications`. It runs on macOS 11 or later, on both Apple silicon and Intel Macs.
2. NoQuit isn't notarized by Apple, so macOS blocks it the first time. Open it once, then go to **System Settings → Privacy & Security** and click **Open Anyway**. Or run:
   ```bash
   xattr -dr com.apple.quarantine /Applications/NoQuit.app
   ```

### Build from source

Requires a Rust toolchain with the `aarch64-apple-darwin` and `x86_64-apple-darwin` targets.

```bash
./bundle.sh            # builds target/NoQuit.app (universal)
./bundle.sh install    # builds, installs to /Applications and launches it
./bundle.sh zip        # builds and zips it as target/NoQuit-<version>.zip
```

On first launch, enable NoQuit in **System Settings → Privacy & Security → Accessibility**. On recent macOS versions this page is called **Device Control and Data Access**.

### Signing and Accessibility access

macOS ties Accessibility access to the app's signing identity. With ad-hoc signing, access has to be granted again after every rebuild.

`bundle.sh` signs with a code signing certificate named **Local Code Signing** if your keychain has one. As long as you keep signing with the same certificate, access survives rebuilds. The certificate can be self-signed and doesn't need to be trusted. Without it, `bundle.sh` falls back to ad-hoc signing.

To create a self-signed certificate:

```bash
cat > cert.cnf <<'EOF'
[ req ]
distinguished_name = dn
prompt = no
x509_extensions = ext
[ dn ]
CN = Local Code Signing
[ ext ]
basicConstraints = critical, CA:false
keyUsage = critical, digitalSignature
extendedKeyUsage = critical, codeSigning
EOF
openssl req -x509 -newkey rsa:2048 -nodes -keyout key.pem -out cert.pem -days 3650 -config cert.cnf
openssl pkcs12 -export -legacy -inkey key.pem -in cert.pem -name "Local Code Signing" -out cert.p12 -passout pass:temp
security import cert.p12 -k ~/Library/Keychains/login.keychain-db -P temp -T /usr/bin/codesign
rm key.pem cert.p12 cert.cnf cert.pem
```

## How it works

1. A `CGEventTap` at the session level watches keyboard events for every app
2. A ⌘Q key-down is swallowed and the ring timer starts
3. Releasing Q or ⌘ cancels the timer (keyUp / flagsChanged events)
4. When the ring is full, NoQuit synthesizes a ⌘Q carrying a marker. The event tap recognizes the marker and lets it through, so the frontmost app quits

## Files

| Path | Purpose |
|---|---|
| `src/main.rs` | Startup and the ring logic |
| `src/sys.rs` | Thin wrappers around the C APIs: keyboard event tap, synthesized ⌘Q, run loop timers, Accessibility |
| `src/hud.rs` | On-screen HUD and ring animation (AppKit / Core Animation) |
| `src/tray.rs` | Menu bar icon and menu |
| `src/exclude.rs` | Excluded apps and the app picker |
| `src/app_delegate.rs` | Feedback when the app is opened again, permission dialog |
| `src/settings.rs` | Settings (`~/Library/Application Support/noquit/`), launch at login, log file |
| `assets/make_icon.py` | Generates the app icon (needs Pillow) |
| `bundle.sh` | Packages and signs the `.app` |
