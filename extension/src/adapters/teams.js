// SPDX-FileCopyrightText: 2026 Robert Corvus
// SPDX-License-Identifier: GPL-3.0-or-later

// Teams DOM contract — CONFIRMED live via Task S spike (2026-07-18,
// teams.cloud.microsoft).
//
// Adapters are *classic* scripts injected immediately before core.js into the
// same isolated world. They declare exactly two globals — APP and CONTRACT —
// and nothing else. `var` is used deliberately so both land on `window`, which
// is what the jsdom tests read.

var APP = 'teams';

var CONTRACT = {
  // The mic/mute control carries a unique id; it exists in the DOM only during a
  // call, so its presence is also the call-presence signal.
  muteButtonSelector: '#microphone-button',

  // Preferred signal is locale-independent: data-state="mic" (live) / "mic-off"
  // (muted). aria-label ("Mute mic" / "Unmute mic") is a fallback for UI variants
  // that might drop data-state; note the fallback IS locale-dependent (English).
  isMuted(el) {
    const state = el.getAttribute('data-state');
    if (state === 'mic-off') return true;
    if (state === 'mic') return false;
    return (el.getAttribute('aria-label') || '').toLowerCase().startsWith('unmute');
  },
};
