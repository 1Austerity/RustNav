/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

//! Cambio local de Oxido: qué funciones delicadas puede usar cada documento. Las reglas están en
//! `servo_constellation_traits::permissions_policy`; aquí, lo que depende de la página.

use script_bindings::codegen::GenericBindings::PermissionStatusBinding::PermissionName;
use servo_constellation_traits::permissions_policy::{ContainerPolicy, FramePolicy};
pub(crate) use servo_constellation_traits::permissions_policy::{Feature, PermissionsPolicy};
use servo_url::ImmutableOrigin;

use crate::dom::bindings::inheritance::Castable;
use crate::dom::element::element::Element;
use crate::dom::html::embedded_content::htmliframeelement::HTMLIFrameElement;
use crate::dom::node::NodeTraits;

fn feature_of(permission: PermissionName) -> Option<Feature> {
    Some(match permission {
        PermissionName::Bluetooth => Feature::Bluetooth,
        PermissionName::Camera => Feature::Camera,
        PermissionName::Gamepad => Feature::Gamepad,
        PermissionName::Geolocation => Feature::Geolocation,
        PermissionName::Microphone => Feature::Microphone,
        PermissionName::Midi => Feature::Midi,
        PermissionName::Screen_wake_lock => Feature::ScreenWakeLock,
        PermissionName::Speaker => Feature::SpeakerSelection,
        PermissionName::Background_sync |
        PermissionName::Device_info |
        PermissionName::Notifications |
        PermissionName::Persistent_storage |
        PermissionName::Push => return None,
    })
}

pub(crate) fn allows_permission(
    policy: &PermissionsPolicy,
    permission: PermissionName,
    origin: &ImmutableOrigin,
) -> bool {
    match (feature_of(permission), permission) {
        (Some(feature), _) => policy.allows(feature, origin),
        // La norma no las reparte entre marcos. Como en los demás navegadores, un marco de otro
        // sitio no puede pedirlas: el usuario creería que las pide la página que visita.
        (
            None,
            PermissionName::Notifications |
            PermissionName::Persistent_storage |
            PermissionName::Push,
        ) => policy.is_first_party,
        (None, _) => true,
    }
}

/// Lo que la página concede ahora mismo a uno de sus marcos.
pub(crate) fn frame_policy(iframe: &HTMLIFrameElement) -> FramePolicy {
    let document = iframe.owner_document();
    let element = iframe.upcast::<Element>();
    let attribute = |name: &str| {
        let name = html5ever::LocalName::from(name);
        element
            .has_attribute(&name)
            .then(|| element.get_string_attribute(&name).to_string())
    };
    let parent_origin = document.origin().immutable().clone();
    let src_origin = attribute("src")
        .filter(|_| attribute("srcdoc").is_none())
        .and_then(|src| document.encoding_parse_a_url(&src).ok())
        .filter(|url| url.scheme() != "about")
        .map_or_else(|| parent_origin.clone(), |url| url.origin());
    FramePolicy {
        parent: (*document.permissions_policy()).clone(),
        container: ContainerPolicy::new(
            attribute("allow").as_deref(),
            attribute("allowfullscreen").is_some(),
            &parent_origin,
            &src_origin,
        ),
        parent_origin,
    }
}
