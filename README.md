# muteme-linux-sync

**A Linux driver that syncs a physical [MuteMe](https://muteme.com) USB mute button with your video
meeting's in-app mute.** Tap the illuminated button to mute/unmute yourself *in the meeting*; muting
inside the meeting app lights the button. Runs on Wayland / PipeWire (developed on Ubuntu + GNOME).
Outside a call the button falls back to OS-level (PipeWire) mic mute. **Microsoft Teams** and
**Zoom** are both supported, in a browser tab or as an installed PWA.

The button is a **proxy** for the meeting app's single mute gate — not a second one — which
eliminates the "double-mute" drift between the OS mic mute and the app's in-app mute.

Supported hardware: **MuteMe Original** (`20a0:42da`) and the newer **`3603:0001`** revision.

## Install

```bash
git clone https://github.com/rcorvus/muteme-linux-sync.git && cd muteme-linux-sync
./dist/install.sh
```

The installer checks prerequisites first and tells you exactly what to install if
anything is missing, builds the binaries, installs the udev rule (the one step needing
`sudo`), enables the systemd `--user` service, writes the native-messaging manifest for
every Chromium-family browser it finds (Chrome, Chromium, Brave, Edge), and then verifies
its own work rather than just claiming success.

Then load the extension once: `chrome://extensions` → Developer mode → **Load unpacked** →
the `extension/` directory. Its ID is pinned by the `key` field in `extension/manifest.json`,
so it is the same on every machine and the installer already knows it.

Use `./dist/install.sh --dry-run` to see every action without changing anything.

**Requirements:** Linux with a systemd user session, PipeWire + WirePlumber (`wpctl`), a
Chromium-family browser, and — when building from source — the Rust toolchain plus
`pkg-config` and the libudev development headers.

## Uninstall

```bash
./dist/uninstall.sh
```

Removes the binaries, service, native-messaging manifests, and udev rule. It unmutes your
microphone first, so a mute held by the daemon cannot outlive it. If another MuteMe install
shares the udev rule, it says so and leaves the rule alone. Removing the browser extension
is the one thing it cannot do for you.

## Supported apps

**Microsoft Teams** and **Zoom**, running in a Chromium-family browser — either an ordinary tab or
the app installed as a PWA. Those are the same thing as far as the sync is concerned: a PWA window
is still a browser tab, so the extension reaches it either way.

**Native desktop clients are out of scope, for both apps.** The sync works by reading and clicking
the meeting app's own controls in the page, so it only reaches what the browser renders. A native
client exposes no page for a content script to attach to, and neither app offers a D-Bus/CLI/API
for mute state, so there would be nothing to drive it with instead.

Applies to both: load the extension *before* opening the meeting app. Chrome does not inject a
content script into a tab that is already open, so if the app is already up, reload it (`Ctrl+R`)
after loading or reloading the extension — otherwise the daemon never receives call state.

### Microsoft Teams

Nothing peculiar in use beyond the note above. Matched on `teams.microsoft.com`,
`teams.cloud.microsoft`, and `teams.live.com` — a Teams URL outside those three is not matched.
Mute state comes from the mic button's locale-independent `data-state` (`mic` / `mic-off`), and
that button (`#microphone-button`) exists in the DOM only during a call, so its presence doubles
as the call-presence signal. A UI variant that drops `data-state` falls back to the `aria-label`
("Mute mic" / "Unmute mic"), which is **English-only**.

### Zoom

- **Zoom names the action, not the state.** Its mic icon and `aria-label` describe what the button
  *will do*, so an "unmute" icon means you are currently muted. The adapter reads the icon
  (`svg.SvgAudioUnmute` / `svg.SvgAudioMute`), which is locale-independent; the `aria-label`
  fallback behind it is **English-only**. The mic button is also matched narrowly
  (`.join-audio-container__btn`) because the "More audio controls" chevron shares the generic
  footer-button class and clicking that opens a menu instead of toggling the mic.
- **Join with the "Join from your browser" link** on Zoom's launch page — clicking a meeting link
  directly hands off to the native client instead. The link is small, sits below "Launch Meeting",
  and sometimes only appears after letting "Launch Meeting" fail once.
- **The meeting UI lives in an iframe.** It runs in a same-origin `<iframe id="webclient">`, and
  the mute control only ever exists in that inner frame — which is why Zoom's content script sets
  `"all_frames": true` and the service worker keys button ownership by `tabId:frameId`. Several
  meeting frames or tabs can be open at once but there is only one physical button, so the first
  frame to report being in a call owns it until that call ends or its tab closes.
- **Installing Zoom "as an app" is cosmetic.** Chrome's **⋮ → Cast, save, and share → Install page
  as app…** gives a windowed look but changes nothing about how the sync works. Zoom's own PWA
  manifest points `prefer_related_applications` at a ChromeOS-only Play Store package and declares
  no `icons`, so Chrome never offers a real install prompt on desktop Linux.

## Try it without hardware

```bash
cargo build
demo/run_demo.sh      # real daemon + a stand-in extension; SIGUSR1 = a button press
```

See [`demo/README.md`](demo/README.md).

## Components

- **daemon** (`daemon/`) — long-running systemd user service; owns the MuteMe over hidraw, does
  the OS-mute fallback, holds mute mode/state and drives the LED. A physical press can be
  simulated with `SIGUSR1`.
- **extension** (`extension/`) — Chrome (MV3) extension. A shared content-script core
  (`src/core.js`) plus one small DOM adapter per meeting app (`src/adapters/teams.js`,
  `src/adapters/zoom.js`); each adapter declares only a mute-control selector and how that
  control expresses muted-ness. The background service worker arbitrates which tab owns the
  button when several meeting tabs are open. Content scripts are **classic** scripts (Chrome
  content scripts cannot use ES modules).
- **shim** (`shim/`) — tiny native-messaging relay Chrome spawns, bridging the extension to the
  daemon over a Unix domain socket.

## License

[GPL-3.0-or-later](LICENSE).
