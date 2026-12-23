//! El vídeo protegido lo dibuja Windows debajo de la ventana (`medios::protegido`). Aquí se deja
//! transparente lo que la página ha pintado con el color `HUECO`, para que se vea.

use std::sync::Arc;

use glow::HasContext;
use medios::protegido::{Escenario, HUECO};
use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
use winit::window::Window;

const VERTICES: &str = "#version 300 es
void main() {
    vec2 punto = vec2(gl_VertexID == 1 ? 3. : -1., gl_VertexID == 2 ? 3. : -1.);
    gl_Position = vec4(punto, 0., 1.);
}";

const COLOR: &str = "#version 300 es
precision highp float;
uniform sampler2D ventana;
uniform vec3 hueco;
out vec4 color;
void main() {
    vec3 pintado = texelFetch(ventana, ivec2(gl_FragCoord.xy), 0).rgb * 255.;
    if (any(greaterThan(abs(pintado - hueco), vec3(.5)))) discard;
    color = vec4(0.);
}";

pub struct Hueco {
    escenario: Escenario,
    gl: Arc<glow::Context>,
    programa: glow::Program,
    vertices: glow::VertexArray,
    copia: glow::Texture,
    medida: (i32, i32),
}

impl Hueco {
    /// `None` si este equipo no puede; el vídeo se queda entonces en negro.
    pub fn nuevo(ventana: &Window, gl: Arc<glow::Context>) -> Option<Self> {
        let RawWindowHandle::Win32(manilla) = ventana.window_handle().ok()?.as_raw() else {
            return None;
        };
        let manilla = manilla.hwnd.get();
        let escenario = Escenario::nuevo(manilla)
            .inspect_err(|error| log::warn!("No se puede enseñar vídeo protegido: {error}"))
            .ok()?;
        // ANGLE lo mira antes de cada fotograma y rehace su superficie con transparencia.
        medios::protegido::ventana_transparente(manilla);
        // SAFETY: el contexto de la ventana está activo y los objetos se usan solo con él.
        let (programa, vertices, copia) = unsafe {
            let programa = gl.create_program().ok()?;
            for (tipo, codigo) in [(glow::VERTEX_SHADER, VERTICES), (glow::FRAGMENT_SHADER, COLOR)] {
                let parte = gl.create_shader(tipo).ok()?;
                gl.shader_source(parte, codigo);
                gl.compile_shader(parte);
                gl.attach_shader(programa, parte);
                gl.delete_shader(parte);
            }
            gl.link_program(programa);
            if !gl.get_program_link_status(programa) {
                log::warn!("El hueco no compila: {}", gl.get_program_info_log(programa));
                return None;
            }
            (programa, gl.create_vertex_array().ok()?, gl.create_texture().ok()?)
        };
        Some(Self { escenario, gl, programa, vertices, copia, medida: (0, 0) })
    }

    /// Coloca los vídeos de `vista`, que empieza en `(x, y)`, y abre su hueco en lo ya dibujado.
    pub fn abrir(&mut self, vista: &str, (x, y): (f32, f32), (ancho, alto): (i32, i32)) {
        let hay = self.escenario.colocar(vista, x, y).unwrap_or_else(|error| {
            log::warn!("No se ha podido colocar el vídeo protegido: {error}");
            false
        });
        let gl = &self.gl;
        // SAFETY: como en `nuevo`; el estado que se cambia lo vuelve a poner quien dibuja después.
        unsafe {
            gl.disable(glow::SCISSOR_TEST);
            gl.disable(glow::BLEND);
            gl.disable(glow::DEPTH_TEST);
            // La ventana ya no es opaca por sí sola.
            gl.color_mask(false, false, false, true);
            gl.clear_color(0., 0., 0., 1.);
            gl.clear(glow::COLOR_BUFFER_BIT);
            gl.color_mask(true, true, true, true);
            if !hay {
                return;
            }
            gl.active_texture(glow::TEXTURE0);
            gl.bind_texture(glow::TEXTURE_2D, Some(self.copia));
            if self.medida != (ancho, alto) {
                self.medida = (ancho, alto);
                gl.copy_tex_image_2d(glow::TEXTURE_2D, 0, glow::RGBA8, 0, 0, ancho, alto, 0);
                for filtro in [glow::TEXTURE_MIN_FILTER, glow::TEXTURE_MAG_FILTER] {
                    gl.tex_parameter_i32(glow::TEXTURE_2D, filtro, glow::NEAREST as i32);
                }
            } else {
                gl.copy_tex_sub_image_2d(glow::TEXTURE_2D, 0, 0, 0, 0, 0, ancho, alto);
            }
            gl.viewport(0, 0, ancho, alto);
            gl.use_program(Some(self.programa));
            let [rojo, verde, azul] = HUECO.map(f32::from);
            let lugar = gl.get_uniform_location(self.programa, "hueco");
            gl.uniform_3_f32(lugar.as_ref(), rojo, verde, azul);
            gl.bind_vertex_array(Some(self.vertices));
            gl.draw_arrays(glow::TRIANGLES, 0, 3);
            gl.bind_vertex_array(None);
            gl.use_program(None);
            gl.bind_texture(glow::TEXTURE_2D, None);
        }
    }
}
