/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

//! Cambio local de Oxido: qué funciones delicadas puede usar cada documento.
//! <https://w3c.github.io/webappsec-permissions-policy/>
//!
//! Decide la cabecera `Permissions-Policy` de cada página y, en los marcos, el atributo `allow`.
//! Se calcula una vez, al crear el documento: cambiar `allow` después no afecta al que ya está.
//! No están los avisos de incumplimiento ni `document.permissionsPolicy`.

use std::sync::Arc;

use http::HeaderMap;
use script_bindings::codegen::GenericBindings::PermissionStatusBinding::PermissionName;
use servo_url::{Host, ImmutableOrigin, ServoUrl};

/// <https://w3c.github.io/webappsec-permissions-policy/#policy-controlled-feature>
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Feature {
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

    fn of(permission: PermissionName) -> Option<Self> {
        Some(match permission {
            PermissionName::Bluetooth => Self::Bluetooth,
            PermissionName::Camera => Self::Camera,
            PermissionName::Gamepad => Self::Gamepad,
            PermissionName::Geolocation => Self::Geolocation,
            PermissionName::Microphone => Self::Microphone,
            PermissionName::Midi => Self::Midi,
            PermissionName::Screen_wake_lock => Self::ScreenWakeLock,
            PermissionName::Speaker => Self::SpeakerSelection,
            PermissionName::Background_sync |
            PermissionName::Device_info |
            PermissionName::Notifications |
            PermissionName::Persistent_storage |
            PermissionName::Push => return None,
        })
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
#[derive(Clone, Debug, Default)]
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
pub(crate) struct ContainerPolicy(Declarations);

impl ContainerPolicy {
    /// <https://w3c.github.io/webappsec-permissions-policy/#process-policy-attributes>
    pub(crate) fn new(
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
#[derive(Clone, Debug)]
pub(crate) struct PermissionsPolicy {
    /// Un bit por función concedida por las páginas que contienen al documento.
    inherited: u16,
    declared: Declarations,
    /// El documento y todas las páginas que lo contienen son del mismo origen.
    is_first_party: bool,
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
    pub(crate) fn nothing() -> Self {
        Self {
            inherited: 0,
            declared: Default::default(),
            is_first_party: false,
        }
    }

    /// <https://w3c.github.io/webappsec-permissions-policy/#define-inherited-policy-in-container>
    pub(crate) fn for_frame(
        parent: &Self,
        parent_origin: &ImmutableOrigin,
        container: &ContainerPolicy,
        origin: &ImmutableOrigin,
    ) -> Self {
        let inherited = Feature::ALL
            .iter()
            .filter(|(feature, _)| {
                parent.allows(*feature, parent_origin) &&
                    parent.allows(*feature, origin) &&
                    match declared(&container.0, *feature) {
                        Some(allowlist) => allowlist.allows(origin),
                        None => feature.is_for_everyone_by_default() || origin == parent_origin,
                    }
            })
            .fold(0, |bits, (feature, _)| bits | feature.bit());
        Self {
            inherited,
            declared: Default::default(),
            is_first_party: parent.is_first_party && origin == parent_origin,
        }
    }

    /// <https://w3c.github.io/webappsec-permissions-policy/#process-response-policy>
    pub(crate) fn with_headers(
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
    pub(crate) fn allows(&self, feature: Feature, origin: &ImmutableOrigin) -> bool {
        self.inherited & feature.bit() != 0 &&
            declared(&self.declared, feature).is_none_or(|allowlist| allowlist.allows(origin))
    }

    pub(crate) fn allows_permission(
        &self,
        permission: PermissionName,
        origin: &ImmutableOrigin,
    ) -> bool {
        match (Feature::of(permission), permission) {
            (Some(feature), _) => self.allows(feature, origin),
            // La norma no las reparte entre marcos. Como en los demás navegadores, un marco de otro
            // sitio no puede pedirlas: el usuario creería que las pide la página que visita.
            (
                None,
                PermissionName::Notifications |
                PermissionName::Persistent_storage |
                PermissionName::Push,
            ) => self.is_first_party,
            (None, _) => true,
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
