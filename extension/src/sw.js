// SPDX-FileCopyrightText: 2026 Robert Corvus
// SPDX-License-Identifier: GPL-3.0-or-later

import { makeRelay } from './background.js';

// MV3 service-worker bootstrap. Only runs inside a real extension context —
// guarded so this module stays side-effect-free if ever imported by a test.
//
// On in-memory relay state: an open native-messaging port extends this worker's
// lifetime, which is why the state usually survives. It is not a guarantee — a
// reaped worker loses `frames` and `owner`. The recovery path is the reconnect
// re-announce in makeRelay plus the content scripts' own next state emission.
//
// Frame-aware: with all_frames: true, a single tab can host several content
// scripts at once (e.g. Zoom's PWA shell frame plus its #webclient meeting
// iframe). makeRelay keys ownership by tab AND frame so a frame with no call
// in it cannot clobber a sibling frame's live call in the same tab.
if (typeof chrome !== 'undefined' && chrome.runtime) {
  const relay = makeRelay({
    connectNative: (name) => chrome.runtime.connectNative(name),
    // Return the promise — makeRelay attaches the .catch, and uses a rejection
    // ("Receiving end does not exist") to release a dead owner frame.
    sendToContent: (tabId, frameId, msg) => chrome.tabs.sendMessage(tabId, msg, { frameId }),
  });

  chrome.runtime.onMessage.addListener((msg, sender) => {
    if (sender && sender.tab) relay.onContentState(sender.tab.id, msg, sender.frameId ?? 0);
  });

  // Neither onRemoved nor tabs.sendMessage requires the "tabs" permission.
  chrome.tabs.onRemoved.addListener((tabId) => relay.onTabRemoved(tabId));
}
