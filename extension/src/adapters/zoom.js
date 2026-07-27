// SPDX-FileCopyrightText: 2026 Robert Corvus
// SPDX-License-Identifier: GPL-3.0-or-later

// Zoom web-client DOM contract — CONFIRMED live 2026-07-20.
//
// Classic script, injected immediately before core.js into the same isolated
// world. Declares exactly two globals: APP and CONTRACT.
//
// The meeting UI lives in a same-origin iframe (#webclient, /start/webmeeting);
// the top-level document is the Zoom Workplace PWA shell and has no mute control.
// That is why the manifest injects with "all_frames": true.

var APP = 'zoom';

var CONTRACT = {
  // Present only during a meeting — confirmed absent after leaving — so its
  // presence is also the call-presence signal. Deliberately NOT the shared
  // .footer-button-base__button: the "More audio controls" chevron carries that
  // base class too, and clicking it opens a menu instead of toggling the mic.
  muteButtonSelector: '.join-audio-container__btn',

  // Locale-independent primary signal. NOTE THE INVERSION: the icon and the
  // aria-label both name the ACTION THE BUTTON PERFORMS, not the current state,
  // so an "unmute" icon means you are currently muted.
  isMuted(el) {
    if (el.querySelector('svg.SvgAudioUnmute')) return true;   // "click to unmute" => muted
    if (el.querySelector('svg.SvgAudioMute')) return false;    // "click to mute"   => live
    // English-only fallback, same role as the aria-label fallback in teams.js.
    return (el.getAttribute('aria-label') || '').toLowerCase().startsWith('unmute');
  },
};
