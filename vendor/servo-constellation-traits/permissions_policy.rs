/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

//! Cambio local de Oxido: qué funciones delicadas puede usar cada documento.
//! <https://w3c.github.io/webappsec-permissions-policy/>
//!
//! Decide la cabecera `Permissions-Policy` de cada página y, en los marcos, el atributo `allow`.
//! Se calcula una vez, al crear el documento: cambiar `allow` después no afecta al que ya está.
//! No están los avisos de incumplimiento ni `document.permissionsPolicy`.
//!
//! La página que contiene un marco puede vivir en otro hilo o en otro proceso, así que cuenta a
//! Constellation lo que concede ([`FramePolicy`]) y le llega al marco con cada carga.

use std::sync::Arc;

use http::HeaderMap;
use serde::{Deserialize, Serialize};
use servo_url::{Host, ImmutableOrigin, ServoUrl};

/// <https://w3c.github.io/webappsec-permissions-policy/#policy-controlled-feature>
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
pub enum Feature {
    Bluetooth,
    Camera,
    EncryptedMedia,
    Fullscreen,
    Gamepad,
    Geolocation,
    Microphone,
    Midi,
    ScreenWakeLock,
    SpeakerSelection,
}

impl Feature {
    const ALL: [(Self, &'static str); 10] = [
        (Self::Bluetooth, "bluetooth"),
        (Self::Camera, "camera"),
        (Self::EncryptedMedia, "encrypted-media"),
        (Self::Fullscreen, "fullscreen"),
        (Self::Gamepad, "gamepad"),
        (Self::Geolocation, "geolocation"),
        (Self::Microphone, "microphone"),
        (Self::Midi, "midi"),
        (Self::ScreenWakeLock, "screen-wake-lock"),
        (Self::SpeakerSelection, "speaker-selection"),
    ];

    fn named(name: &str) -> Option<Self> {
        Self::ALL
            .iter()
            .find_map(|(feature, known)| (*known == name).then_some(*feature))
    }

    /// Las demás son solo para la propia página y los marcos de su mismo origen.
    /// <https://w3c.github.io/webappsec-permissions-policy/#default-allowlists>
    fn is_for_everyone_by_default(self) -> bool {
        self == Self::Gamepad
    }

    fn bit(self) -> u16 {
        1 << self as u16
    }
}

/// <https://w3c.github.io/webappsec-permissions-policy/#allowlists>
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
struct Allowlist {
    everyone: bool,
    /// Se concedió a lo que indica `src`. Cuenta para los marcos aislados, cuyo origen es opaco.
    src: bool,
    origins: Vec<ImmutableOrigin>,
}

impl Allowlist {
    fn everyone() -> Self {
        Self {
            everyone: true,
            ..Default::default()
        }
    }

    fn allows(&self, origin: &ImmutableOrigin) -> bool {
        self.everyone ||
            (self.src && !origin.is_tuple()) ||
            self.origins.iter().any(|allowed| {
                allowed == origin || is_subdomain(allowed, origin).unwrap_or(false)
            })
    }

    fn push_url(&mut self, url: &str) {
        let Ok(url) = ServoUrl::parse(url) else {
            return;
        };
        let has_credentials = !url.username().is_empty() || url.password().is_some();
        let origin = url.origin();
        if url.scheme() != "blob" && !has_credentials && origin.is_tuple() {
            self.origins.push(origin);
        }
    }
}

/// Si `origin` es un subdominio de `pattern`, que empieza por `*.`.
fn is_subdomain(pattern: &ImmutableOrigin, origin: &ImmutableOrigin) -> Option<bool> {
    let (Host::Domain(pattern_host), Host::Domain(host)) = (pattern.host()?, origin.host()?) else {
        return None;
    };
    let parent = pattern_host.strip_prefix('*')?;
    Some(
        parent.starts_with('.') &&
            host.len() > parent.len() &&
            host.ends_with(parent) &&
            pattern.scheme() == origin.scheme() &&
            pattern.port() == origin.port(),
    )
}

type Declarations = Vec<(Feature, Allowlist)>;

fn declared(declarations: &Declarations, feature: Feature) -> Option<&Allowlist> {
    declarations
        .iter()
        .find_map(|(declared, allowlist)| (*declared == feature).then_some(allowlist))
}

/// Lo que concede un `<iframe>` con sus atributos.
/// <https://w3c.github.io/webappsec-permissions-policy/#container-policy>
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub struct ContainerPolicy(Declarations);

impl ContainerPolicy {
    /// <https://w3c.github.io/webappsec-permissions-policy/#process-policy-attributes>
    pub fn new(
        allow: Option<&str>,
        allowfullscreen: bool,
        parent: &ImmutableOrigin,
        src: &ImmutableOrigin,
    ) -> Self {
        let mut declarations = Declarations::new();
        for directive in allow.into_iter().flat_map(|allow| allow.split(';')) {
            let mut tokens = directive.split_ascii_whitespace().peekable();
            let Some(feature) = tokens.next().and_then(Feature::named) else {
                continue;
            };
            if declared(&declarations, feature).is_some() {
                continue;
            }
            let mut list = Allowlist {
                src: tokens.peek().is_none(),
                ..Default::default()
            };
            for token in tokens {
                if token == "*" {
                    list.everyone = true;
                } else if token.eq_ignore_ascii_case("'src'") {
                    list.src = true;
                } else if token.eq_ignore_ascii_case("'self'") {
                    list.origins.push(parent.clone());
                } else {
                    list.push_url(token);
                }
            }
            if list.src {
                list.origins.push(src.clone());
            }
            declarations.push((feature, list));
        }
        // Lo que diga `allow` manda sobre `allowfullscreen`.
        if allowfullscreen && declared(&declarations, Feature::Fullscreen).is_none() {
            declarations.push((Feature::Fullscreen, Allowlist::everyone()));
        }
        Self(declarations)
    }
}

/// <https://w3c.github.io/webappsec-permissions-policy/#permissions-policy>
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct PermissionsPolicy {
    /// Un bit por función concedida por las páginas que contienen al documento.
    inherited: u16,
    declared: Declarations,
    /// El documento y todas las páginas que lo contienen son del mismo origen.
    pub is_first_party: bool,
}

impl Default for PermissionsPolicy {
    /// La de una página que no está dentro de otra.
    fn default() -> Self {
        Self {
            inherited: u16::MAX,
            declared: Default::default(),
            is_first_party: true,
        }
    }
}

impl PermissionsPolicy {
    /// La de un marco del que no se sabe quién lo contiene.
    pub fn nothing() -> Self {
        Self {
            inherited: 0,
            declared: Default::default(),
            is_first_party: false,
        }
    }

    /// <https://w3c.github.io/webappsec-permissions-policy/#process-response-policy>
    pub fn with_headers(
        mut self,
        headers: Option<&HeaderMap>,
        origin: &ImmutableOrigin,
    ) -> Arc<Self> {
        let values: Vec<&str> = headers
            .into_iter()
            .flat_map(|headers| headers.get_all("permissions-policy"))
            .filter_map(|value| value.to_str().ok())
            .collect();
        self.declared = parse_header(&values.join(","), origin).unwrap_or_default();
        Arc::new(self)
    }

    /// <https://w3c.github.io/webappsec-permissions-policy/#get-feature-value-for-origin>
    pub fn allows(&self, feature: Feature, origin: &ImmutableOrigin) -> bool {
        self.inherited & feature.bit() != 0 &&
            declared(&self.declared, feature).is_none_or(|allowlist| allowlist.allows(origin))
    }
}

/// Lo que una página concede a uno de sus marcos.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct FramePolicy {
    pub parent: PermissionsPolicy,
    pub parent_origin: ImmutableOrigin,
    pub container: ContainerPolicy,
}

impl FramePolicy {
    /// Lo que puede usar un documento de `origin` dentro del marco.
    /// <https://w3c.github.io/webappsec-permissions-policy/#define-inherited-policy-in-container>
    pub fn for_document(&self, origin: &ImmutableOrigin) -> PermissionsPolicy {
        let inherited = Feature::ALL
            .iter()
            .filter(|(feature, _)| {
                self.parent.allows(*feature, &self.parent_origin) &&
                    self.parent.allows(*feature, origin) &&
                    match declared(&self.container.0, *feature) {
                        Some(allowlist) => allowlist.allows(origin),
                        None => {
                            feature.is_for_everyone_by_default() || *origin == self.parent_origin
                        },
                    }
            })
            .fold(0, |bits, (feature, _)| bits | feature.bit());
        PermissionsPolicy {
            inherited,
            declared: Default::default(),
            is_first_party: self.parent.is_first_party && *origin == self.parent_origin,
        }
    }
}

/// Un diccionario de <https://www.rfc-editor.org/rfc/rfc9651.html>, como
/// `camera=(), fullscreen=(self "https://a.com"), gamepad=*`. Si está mal escrito no cuenta nada.
fn parse_header(value: &str, origin: &ImmutableOrigin) -> Option<Declarations> {
    let mut declarations = Declarations::new();
    let mut rest = value.trim();
    while !rest.is_empty() {
        let end = rest
            .find(|c: char| !matches!(c, 'a'..='z' | '0'..='9' | '_' | '-' | '.' | '*'))
            .unwrap_or(rest.len());
        let name;
        (name, rest) = rest.split_at(end);
        if !name.starts_with(|c: char| c == '*' || c.is_ascii_lowercase()) {
            return None;
        }
        let mut allowlist = Allowlist::default();
        if let Some(value) = rest.strip_prefix('=') {
            if let Some(mut items) = value.strip_prefix('(') {
                loop {
                    items = items.trim_start_matches(' ');
                    if let Some(after) = items.strip_prefix(')') {
                        rest = after;
                        break;
                    }
                    items = skip_parameters(parse_item(items, &mut allowlist, origin)?)?;
                    if !items.starts_with([' ', ')']) {
                        return None;
                    }
                }
            } else {
                rest = parse_item(value, &mut allowlist, origin)?;
            }
        }
        rest = skip_parameters(rest)?.trim_start();
        if let Some(feature) = Feature::named(name) {
            declarations.retain(|(declared, _)| *declared != feature);
            declarations.push((feature, allowlist));
        }
        if let Some(after) = rest.strip_prefix(',') {
            rest = after.trim_start();
        } else if !rest.is_empty() {
            return None;
        }
    }
    Some(declarations)
}

/// Lee un valor, lo añade a la lista si dice algo, y devuelve lo que queda.
fn parse_item<'a>(
    text: &'a str,
    allowlist: &mut Allowlist,
    origin: &ImmutableOrigin,
) -> Option<&'a str> {
    if let Some(quoted) = text.strip_prefix('"') {
        let mut string = String::new();
        let mut characters = quoted.char_indices();
        while let Some((index, character)) = characters.next() {
            match character {
                '"' => {
                    allowlist.push_url(&string);
                    return Some(&quoted[index + 1..]);
                },
                '\\' => string.push(characters.next()?.1),
                _ => string.push(character),
            }
        }
        return None;
    }
    let end = text
        .find([' ', ')', ',', ';', '(', '"', '='])
        .unwrap_or(text.len());
    let (token, rest) = text.split_at(end);
    match token {
        "" => return None,
        "*" => allowlist.everyone = true,
        "self" => allowlist.origins.push(origin.clone()),
        _ => {},
    }
    Some(rest)
}

/// Los parámetros, como `;report-to=grupo`, no cambian nada aquí.
fn skip_parameters(mut text: &str) -> Option<&str> {
    while let Some(after) = text.strip_prefix(';') {
        let after = after.trim_start_matches(' ');
        let end = after
            .find([' ', ')', ',', ';', '('])
            .unwrap_or(after.len());
        text = match after.find("=\"").filter(|quote| *quote < end) {
            Some(quote) => parse_item(
                &after[quote + 1..],
                &mut Allowlist::default(),
                &ImmutableOrigin::new_opaque(),
            )?,
            None => &after[end..],
        };
    }
    Some(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn origin(url: &str) -> ImmutableOrigin {
        ServoUrl::parse(url).unwrap().origin()
    }

    fn page(header: &'static str, origin: &ImmutableOrigin) -> PermissionsPolicy {
        let mut headers = HeaderMap::new();
        headers.insert("permissions-policy", header.parse().unwrap());
        (*PermissionsPolicy::default().with_headers(Some(&headers), origin)).clone()
    }

    fn frame(header: &'static str, allow: Option<&str>, fullscreen: bool) -> FramePolicy {
        let parent_origin = origin("https://page.com");
        FramePolicy {
            parent: page(header, &parent_origin),
            container: ContainerPolicy::new(
                allow,
                fullscreen,
                &parent_origin,
                &origin("https://game.com"),
            ),
            parent_origin,
        }
    }

    #[test]
    fn a_frame_gets_only_what_its_page_grants() {
        let (page, game, other) = (
            origin("https://page.com"),
            origin("https://game.com"),
            origin("https://other.com"),
        );
        let bare = frame("", None, false);
        assert!(bare.for_document(&page).allows(Feature::Fullscreen, &page));
        assert!(bare.for_document(&page).is_first_party);
        assert!(!bare.for_document(&game).allows(Feature::Fullscreen, &game));
        assert!(!bare.for_document(&game).is_first_party);
        assert!(bare.for_document(&game).allows(Feature::Gamepad, &game));

        let granted = frame("", Some("camera; microphone *"), true);
        assert!(granted.for_document(&game).allows(Feature::Camera, &game));
        assert!(!granted.for_document(&other).allows(Feature::Camera, &other));
        assert!(granted.for_document(&other).allows(Feature::Microphone, &other));
        assert!(granted.for_document(&other).allows(Feature::Fullscreen, &other));
    }

    #[test]
    fn the_header_of_the_page_is_above_the_attributes() {
        let game = origin("https://game.com");
        let refused = frame("camera=()", Some("camera *"), false);
        assert!(!refused.for_document(&game).allows(Feature::Camera, &game));
        let only_the_page = frame("camera=(self)", Some("camera *"), false);
        assert!(!only_the_page.for_document(&game).allows(Feature::Camera, &game));
        let both = frame("camera=(self \"https://game.com\")", Some("camera *"), false);
        assert!(both.for_document(&game).allows(Feature::Camera, &game));
        // Mal escrita, no cuenta nada.
        let broken = frame("camera=(", Some("camera *"), false);
        assert!(broken.for_document(&game).allows(Feature::Camera, &game));
    }

    #[test]
    fn a_frame_inside_a_frame_gets_no_more_than_the_outer_one() {
        let (game, inner) = (origin("https://game.com"), origin("https://inner.com"));
        let nested = FramePolicy {
            parent: frame("", Some("camera"), false).for_document(&game),
            container: ContainerPolicy::new(Some("camera; microphone"), true, &game, &inner),
            parent_origin: game,
        };
        let policy = nested.for_document(&inner);
        assert!(policy.allows(Feature::Camera, &inner));
        assert!(!policy.allows(Feature::Microphone, &inner));
        assert!(!policy.allows(Feature::Fullscreen, &inner));
    }
}
