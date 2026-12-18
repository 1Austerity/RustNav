/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

// Cambio local de Oxido.
// https://w3c.github.io/media-capabilities/

partial interface Navigator {
  [SameObject] readonly attribute MediaCapabilities mediaCapabilities;
};

[Exposed=Window]
interface MediaCapabilities {
  [NewObject] Promise<MediaCapabilitiesDecodingInfo> decodingInfo(MediaDecodingConfiguration configuration);
};

enum MediaDecodingType { "file", "media-source", "webrtc" };

dictionary VideoConfiguration {
  required DOMString contentType;
  required unsigned long width;
  required unsigned long height;
  required unsigned long long bitrate;
  required double framerate;
  DOMString transferFunction = "srgb";
};

dictionary AudioConfiguration {
  required DOMString contentType;
};

dictionary MediaDecodingConfiguration {
  required MediaDecodingType type;
  VideoConfiguration video;
  AudioConfiguration audio;
};

dictionary MediaCapabilitiesDecodingInfo {
  required boolean supported;
  required boolean smooth;
  required boolean powerEfficient;
};
