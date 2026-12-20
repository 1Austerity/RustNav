/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

// Cambio local de Oxido.

use dom_struct::dom_struct;
use js::context::JSContext;
use script_bindings::reflector::{Reflector, reflect_dom_object};
use servo_canvas_traits::webgl::TexFormat;

use super::{WebGLExtension, WebGLExtensionSpec, WebGLExtensions};
use crate::dom::bindings::reflector::DomGlobal;
use crate::dom::bindings::root::DomRoot;
use crate::dom::webgl::webglrenderingcontext::WebGLRenderingContext;
use crate::dom::webgl::webgltexture::{TexCompression, TexCompressionValidation};

#[dom_struct]
pub(crate) struct WEBGLCompressedTextureS3TCsRGB {
    reflector_: Reflector,
}

impl WEBGLCompressedTextureS3TCsRGB {
    fn new_inherited() -> WEBGLCompressedTextureS3TCsRGB {
        Self {
            reflector_: Reflector::new(),
        }
    }
}

impl WebGLExtension for WEBGLCompressedTextureS3TCsRGB {
    type Extension = WEBGLCompressedTextureS3TCsRGB;
    fn new(cx: &mut JSContext, ctx: &WebGLRenderingContext) -> DomRoot<WEBGLCompressedTextureS3TCsRGB> {
        reflect_dom_object(cx, Box::new(Self::new_inherited()), &*ctx.global())
    }

    fn spec() -> WebGLExtensionSpec {
        WebGLExtensionSpec::All
    }

    fn is_supported(ext: &WebGLExtensions) -> bool {
        // ANGLE reparte estos formatos en extensiones con nombres distintos según la versión.
        ext.supports_any_gl_extension(&[
            "GL_EXT_texture_compression_s3tc_srgb",
            "GL_NV_sRGB_formats",
        ])
    }

    fn enable(ext: &WebGLExtensions) {
        ext.add_tex_compression_formats(&[
            TexCompression {
                format: TexFormat::CompressedSrgbS3tcDxt1,
                bytes_per_block: 8,
                block_width: 4,
                block_height: 4,
                validation: TexCompressionValidation::S3TC,
            },
            TexCompression {
                format: TexFormat::CompressedSrgbAlphaS3tcDxt1,
                bytes_per_block: 8,
                block_width: 4,
                block_height: 4,
                validation: TexCompressionValidation::S3TC,
            },
            TexCompression {
                format: TexFormat::CompressedSrgbAlphaS3tcDxt3,
                bytes_per_block: 16,
                block_width: 4,
                block_height: 4,
                validation: TexCompressionValidation::S3TC,
            },
            TexCompression {
                format: TexFormat::CompressedSrgbAlphaS3tcDxt5,
                bytes_per_block: 16,
                block_width: 4,
                block_height: 4,
                validation: TexCompressionValidation::S3TC,
            },
        ]);
    }

    fn name() -> &'static str {
        "WEBGL_compressed_texture_s3tc_srgb"
    }
}
