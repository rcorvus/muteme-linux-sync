// SPDX-FileCopyrightText: 2026 Robert Corvus
// SPDX-License-Identifier: GPL-3.0-or-later

/**
 * Relay between the meeting tabs and the daemon, and the arbiter of which tab
 * owns the physical button.
 *
 * Several meeting tabs can be open at once (a Teams PWA parked all day, a Zoom
 * call, ...), but there is only one button. Exactly one tab is the `owner`; only
 * its state reaches the daemon and only it receives toggles. Ownership is
 * STICKY: once a tab is in a call it keeps the button until its call ends or the
 * tab closes, so a second app joining a call cannot steal it mid-conversation.
 *
 * Pure function of its injected dependencies (no `chrome` references), so the
 * whole state machine is unit-testable under plain node. sw.js does the wiring.
 */
export function makeRelay({ connectNative, sendToContent }) {
  let port;
  // Keyed by `${tabId}:${frameId}` — a tab can host several content-script
  // instances at once (e.g. Zoom's PWA shell frame plus its #webclient
  // meeting iframe), and only one of those frames actually has a mute
  // control. Keying by tabId alone would let a frame with no call in it
  // overwrite a sibling frame's live call in the same tab.
  const frames = new Map();  // key -> { tabId, frameId, app, inCall, muted }
  let owner = null;          // frame key currently owning the button, or null
  let lastSent = null;       // JSON of the last aggregate sent, for de-duping
  let everConnected = false;

  const keyOf = (tabId, frameId) => `${tabId}:${frameId}`;

  /** Re-elect the owner. `preferred` (if in a call) wins a vacant seat. */
  const elect = (preferred) => {
    if (owner !== null && frames.get(owner)?.inCall) return;    // sticky: incumbent holds
    owner = null;
    if (preferred !== null && frames.get(preferred)?.inCall) { owner = preferred; return; }
    for (const [key, s] of frames) {
      if (s.inCall) { owner = key; return; }                    // insertion order
    }
  };

  /**
   * Publish the owner-derived aggregate to the daemon, but only when it changes.
   * `opts.resync` marks a re-announce after a reconnect. It rides on the wire
   * message but is deliberately NOT part of the de-dupe key, so the following
   * identical state does not read as a change and re-send.
   */
  const publish = (opts) => {
    const s = owner !== null ? frames.get(owner) : null;
    const agg = s
      ? { type: 'state', inCall: true, muted: s.muted, app: s.app }
      : { type: 'state', inCall: false, muted: false };
    const key = JSON.stringify(agg);
    if (key === lastSent) return;
    const wire = opts && opts.resync ? { ...agg, resync: true } : agg;
    // Record as sent ONLY if the send actually landed. postMessage throws on a
    // port that dropped since we captured it, and a state we never delivered has
    // to stay eligible for the next publish — otherwise the daemon's view of the
    // call is silently frozen at whatever it last received.
    try {
      port.postMessage(wire);
      lastSent = key;
    } catch {
      lastSent = null;
    }
  };

  /** Forget a frame whose content script is gone, then re-elect and republish. */
  const dropFrame = (key) => {
    frames.delete(key);
    if (owner === key) owner = null;
    elect(null);
    publish();
  };

  // "The receiver is gone" — the only rejection that should cost a frame the
  // button. Anything else (or a healthy listener that resolves with undefined)
  // must NOT, or every press would kill the owner.
  const gone = (e) => /Receiving end does not exist|No tab with id|Frame with ID/i
    .test(String((e && e.message) || e));

  /**
   * Deliver a toggle to whichever frame currently owns the button. If that
   * frame turns out to be dead, release it and hand the SAME press to the newly
   * elected owner rather than dropping it — otherwise the first press after a
   * meeting frame vanishes is silently swallowed. Terminates because `frames`
   * shrinks on every drop.
   */
  const sendToggle = (msg) => {
    if (owner === null) return;
    const target = owner;
    const rec = frames.get(target);
    const release = (e) => {
      if (!gone(e) || frames.get(target) !== rec) return;
      dropFrame(target);
      sendToggle(msg);
    };
    // Promise.resolve() does not wrap a throw raised BEFORE the promise exists —
    // chrome.tabs.sendMessage throws synchronously on a bad tabId.
    try {
      Promise.resolve(sendToContent(rec.tabId, rec.frameId, msg)).catch(release);
    } catch (e) {
      release(e);
    }
  };

  const connect = () => {
    port = connectNative('io.github.rcorvus.muteme_linux_sync');
    port.onMessage.addListener((msg) => {
      if (msg && msg.type === 'toggle') sendToggle(msg);
    });
    port.onDisconnect.addListener(() => { setTimeout(connect, 1000); });

    // On RE-connect only: the daemon resets itself to OS mode whenever the
    // extension drops (controller.rs `on_ext_disconnect`), so it has forgotten
    // any call in progress. Our de-dupe would otherwise suppress the re-announce,
    // leaving the daemon in OS mode for the rest of a live call — and the next
    // `inCall:true` would then run `os.set_muted(false)`, un-muting a user who
    // had OS-muted themselves in the meantime. Forget what we think it knows.
    // The resync flag tells the daemon not to release the OS gate on this
    // particular transition, since it may be exactly that deliberate OS-mute
    // it would otherwise silently undo.
    if (everConnected) {
      lastSent = null;
      publish({ resync: true });
    }
    everConnected = true;
  };
  connect();

  return {
    // frameId defaults to 0 — genuinely the top frame's id in Chrome — so
    // every caller/test that predates frame-awareness keeps behaving exactly
    // as before.
    onContentState: (tabId, state, frameId = 0) => {
      const key = keyOf(tabId, frameId);
      frames.set(key, { tabId, frameId, app: state.app, inCall: state.inCall, muted: state.muted });
      elect(key);
      publish();
    },
    onTabRemoved: (tabId) => {
      for (const [key, s] of frames) {
        if (s.tabId === tabId) {
          frames.delete(key);
          if (owner === key) owner = null;
        }
      }
      elect(null);
      publish();
    },
  };
}
