// SPDX-FileCopyrightText: 2026 Robert Corvus
// SPDX-License-Identifier: GPL-3.0-or-later

// Shared content-script core, app-agnostic. MUST be a *classic* script — Chrome
// content scripts cannot use ES `import`/`export` (static module syntax throws
// before any code runs).
//
// The manifest injects a per-app adapter immediately BEFORE this file, into the
// same isolated world. That adapter has already declared two globals this file
// consumes: APP (string label) and CONTRACT ({ muteButtonSelector, isMuted }).
// Unit tests load a stub adapter plus this file into jsdom and call the globals
// declared here.

function readState(doc) {
  const btn = doc.querySelector(CONTRACT.muteButtonSelector);
  if (!btn) return { inCall: false, muted: false };
  return { inCall: true, muted: CONTRACT.isMuted(btn) };
}

function requestToggle(doc) {
  const btn = doc.querySelector(CONTRACT.muteButtonSelector);
  if (btn) btn.click();
}

function wireObserver(doc, onState) {
  let last = null;
  const emit = () => {
    const s = readState(doc);
    const key = JSON.stringify(s);
    if (key === last) return;
    last = key;
    onState(s);
  };
  const obs = new doc.defaultView.MutationObserver(emit);
  obs.observe(doc.body, { subtree: true, attributes: true, childList: true,
    attributeFilter: ['data-state', 'aria-label'] });
  emit(); // connect-time reconciliation
  return obs;
}

// Zoom navigates away from the meeting page when a call ends, destroying this
// content script with no final state message. Without an explicit "I'm gone"
// the service worker would hold this tab as the button's owner forever.
function wirePageHide(win, onState) {
  win.addEventListener('pagehide', () => onState({ inCall: false, muted: false }));
}

// pagehide also fires when the page enters the back/forward cache, not only on
// teardown — so the release above can happen to a tab that is still very much in
// a call. On restore, re-announce the truth. This deliberately bypasses
// wireObserver's `last` de-dupe: the page resumes with no DOM mutation, so the
// observer would recompute an identical key and stay silent, leaving the button
// released while the user is still talking.
function wirePageShow(win, doc, onState) {
  win.addEventListener('pageshow', (e) => { if (e.persisted) onState(readState(doc)); });
}

// chrome-runtime bridge: relay this content script's state to the background
// service worker, and apply toggle requests it sends back. Guarded so the jsdom
// unit tests (no `chrome` global) evaluate the file without side effects.
if (typeof chrome !== 'undefined' && chrome.runtime) {
  const send = (state) => chrome.runtime.sendMessage({ ...state, app: APP });
  wireObserver(document, send);
  wirePageHide(window, send);
  wirePageShow(window, document, send);
  chrome.runtime.onMessage.addListener((msg) => {
    if (msg && msg.type === 'toggle') requestToggle(document);
  });
}
