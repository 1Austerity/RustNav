/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

// Cambio local de Oxido: extensión WEBGL_debug_shaders. Algunas webs (Stripe, por ejemplo)
// la exigen para dibujar su fondo con WebGL.

use dom_struct::dom_struct;
use js::context::JSContext;
use script_bindings::reflector::{Reflector, reflect_dom_object};

use super::{WebGLExtension, WebGLExtensionSpec, WebGLExtensions};
use crate::dom::bindings::codegen::Bindings::WEBGLDebugShadersBinding::WEBGLDebugShadersMethods;
use crate::dom::bindings::reflector::DomGlobal;
use crate::dom::bindings::root::DomRoot;
use crate::dom::bindings::str::DOMString;
use crate::dom::webgl::webglrenderingcontext::WebGLRenderingContext;
use crate::dom::webgl::webglshader::WebGLShader;

#[dom_struct]
pub(crate) struct WEBGLDebugShaders {
    reflector_: Reflector,
}

impl WEBGLDebugShaders {
    fn new_inherited() -> WEBGLDebugShaders {
        Self {
            reflector_: Reflector::new(),
        }
    }
}

impl WEBGLDebugShadersMethods<crate::DomTypeHolder> for WEBGLDebugShaders {
    /// <https://www.khronos.org/registry/webgl/extensions/WEBGL_debug_shaders/>
    fn GetTranslatedShaderSource(&self, shader: &WebGLShader) -> DOMString {
        shader.translated_source()
    }
}

impl WebGLExtension for WEBGLDebugShaders {
    type Extension = WEBGLDebugShaders;
    fn new(cx: &mut JSContext, ctx: &WebGLRenderingContext) -> DomRoot<WEBGLDebugShaders> {
        reflect_dom_object(cx, Box::new(Self::new_inherited()), &*ctx.global())
    }

    fn spec() -> WebGLExtensionSpec {
        WebGLExtensionSpec::All
    }

    fn is_supported(_ext: &WebGLExtensions) -> bool {
        true
    }

    fn enable(_ext: &WebGLExtensions) {}

    fn name() -> &'static str {
        "WEBGL_debug_shaders"
    }
}
