/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

// https://drafts.csswg.org/web-animations-1/#animation

[Exposed=Window, Pref="dom_web_animations_enabled"]
interface Animation : EventTarget {
  // Cambio local de Oxido: estaba casi todo sin hacer.
  constructor(optional AnimationEffect? effect = null,
              optional AnimationTimeline? timeline);
           attribute DOMString                id;
           attribute AnimationEffect?         effect;
           attribute AnimationTimeline?       timeline;
           attribute double?                  startTime;
  [SetterThrows] attribute double?            currentTime;
           attribute double                   playbackRate;
  readonly attribute double?                  overallProgress;
  readonly attribute AnimationPlayState       playState;
  readonly attribute AnimationReplaceState    replaceState;
  readonly attribute boolean                  pending;
  readonly attribute Promise<Animation>       ready;
  readonly attribute Promise<Animation>       finished;
           attribute EventHandler             onfinish;
           attribute EventHandler             oncancel;
           attribute EventHandler             onremove;
  undefined cancel();
  [Throws] undefined finish();
  [Throws] undefined play();
  [Throws] undefined pause();
  undefined updatePlaybackRate(double playbackRate);
  [Throws] undefined reverse();
  undefined persist();
  [CEReactions, Throws] undefined commitStyles();
};

// https://drafts.csswg.org/web-animations-1/#enumdef-animationplaystate
enum AnimationPlayState { "idle", "running", "paused", "finished" };

// https://drafts.csswg.org/web-animations-1/#enumdef-animationreplacestate
enum AnimationReplaceState { "active", "removed", "persisted" };
