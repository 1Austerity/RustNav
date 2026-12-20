// Casos de memoria_compartida.rs. Cada uno lanza una excepción si algo no es como debe.
const memoria = new WebAssembly.Memory({ initial: 2, maximum: 4, shared: true });
const compartido = memoria.buffer;
const U8 = new Uint8Array(compartido);
const F32 = new Float32Array(compartido);
const I32 = new Int32Array(compartido);
const U32 = new Uint32Array(compartido);

function contexto(version) {
  const lienzo = document.createElement("canvas");
  lienzo.width = lienzo.height = 4;
  const gl = lienzo.getContext(version === 2 ? "webgl2" : "webgl", { stencil: true });
  if (!gl) throw new Error("no hay WebGL");
  return gl;
}

function sinErrores(gl) { igual(gl.getError(), 0); }

function conTextura(gl) {
  const textura = gl.createTexture();
  gl.bindTexture(gl.TEXTURE_2D, textura);
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.NEAREST);
  return textura;
}

function leer(gl, ancho, alto) {
  const marco = gl.createFramebuffer();
  gl.bindFramebuffer(gl.FRAMEBUFFER, marco);
  gl.framebufferTexture2D(gl.FRAMEBUFFER, gl.COLOR_ATTACHMENT0, gl.TEXTURE_2D,
    gl.getParameter(gl.TEXTURE_BINDING_2D), 0);
  const salida = new Uint8Array(ancho * alto * 4);
  gl.readPixels(0, 0, ancho, alto, gl.RGBA, gl.UNSIGNED_BYTE, salida);
  return salida;
}

function programa(gl, vertices, colores) {
  const p = gl.createProgram();
  for (const [tipo, codigo] of [[gl.VERTEX_SHADER, vertices], [gl.FRAGMENT_SHADER, colores]]) {
    const s = gl.createShader(tipo);
    gl.shaderSource(s, codigo);
    gl.compileShader(s);
    if (!gl.getShaderParameter(s, gl.COMPILE_STATUS)) throw new Error(gl.getShaderInfoLog(s));
    gl.attachShader(p, s);
  }
  gl.linkProgram(p);
  if (!gl.getProgramParameter(p, gl.LINK_STATUS)) throw new Error(gl.getProgramInfoLog(p));
  gl.useProgram(p);
  return p;
}

const serie = (n, desde = 1) => Array.from({ length: n }, (_, i) => (i * 7 + desde) & 255);

const casos = {
  "texto: decode de un trozo"() {
    U8.set(new TextEncoder().encode("¡Hola, señor!"), 100);
    igual(new TextDecoder().decode(U8.subarray(100, 115)), "¡Hola, señor!");
    igual(new TextDecoder("utf-8", { fatal: true }).decode(new DataView(compartido, 102, 4)), "Hola");
  },
  "texto: decode del búfer entero"() {
    U8[0] = 65;
    const texto = new TextDecoder().decode(compartido);
    igual([texto.length, texto[0]], [compartido.byteLength, "A"]);
  },
  "texto: decode por partes"() {
    U8.set([0xE2, 0x82, 0xAC, 0x21], 8);
    const d = new TextDecoder();
    igual(d.decode(U8.subarray(8, 10), { stream: true }), "");
    U8[8] = 1;
    igual(d.decode(U8.subarray(10, 12)), "€!");
  },
  "texto: decode tras ampliar la memoria"() {
    U8.set([72, 105], 4);
    memoria.grow(1);
    igual(new TextDecoder().decode(U8.subarray(4, 6)), "Hi");
  },
  "texto: encodeInto"() {
    const r = new TextEncoder().encodeInto("añ€𝄞z", U8.subarray(40, 50));
    igual([r.read, r.written], [5, 10]);
    igual(U8.slice(39, 52), [0, 97, 0xC3, 0xB1, 0xE2, 0x82, 0xAC, 0xF0, 0x9D, 0x84, 0x9E, 0, 0]);
    const corto = new TextEncoder().encodeInto("a€", U8.subarray(60, 63));
    igual([corto.read, corto.written, U8[61]], [1, 1, 0]);
  },
  async "texto: TextDecoderStream"() {
    U8.set([72, 105], 4);
    const s = new TextDecoderStream();
    const escribe = s.writable.getWriter();
    escribe.write(U8.subarray(4, 6));
    escribe.close();
    igual((await s.readable.getReader().read()).value, "Hi");
  },

  "webgl2: bufferData y bufferSubData"() {
    const gl = contexto(2);
    U8.set(serie(64), 1000);
    gl.bindBuffer(gl.ARRAY_BUFFER, gl.createBuffer());
    const salida = new Uint8Array(16);
    const comprueba = debe => {
      sinErrores(gl);
      gl.getBufferSubData(gl.ARRAY_BUFFER, 0, salida);
      igual(salida, debe);
    };
    gl.bufferData(gl.ARRAY_BUFFER, U8.subarray(1000, 1016), gl.STATIC_DRAW);
    comprueba(serie(16));
    gl.bufferData(gl.ARRAY_BUFFER, U8, gl.STATIC_DRAW, 1001, 16);
    comprueba(serie(16, 8));
    gl.bufferSubData(gl.ARRAY_BUFFER, 4, U8.subarray(1020, 1024));
    comprueba([...serie(4, 8), ...serie(4, 141), ...serie(8, 64)]);
    gl.bufferSubData(gl.ARRAY_BUFFER, 8, F32, 250, 2);
    comprueba([...serie(4, 8), ...serie(4, 141), ...serie(8)]);
    gl.bufferData(gl.ARRAY_BUFFER, compartido, gl.STATIC_DRAW);
    sinErrores(gl);
    igual(gl.getBufferParameter(gl.ARRAY_BUFFER, gl.BUFFER_SIZE), compartido.byteLength);
    gl.bufferSubData(gl.ARRAY_BUFFER, 0, U8, 1000, compartido.byteLength);
    igual(gl.getError(), gl.INVALID_VALUE);
  },
  "webgl2: getBufferSubData"() {
    const gl = contexto(2);
    gl.bindBuffer(gl.ARRAY_BUFFER, gl.createBuffer());
    gl.bufferData(gl.ARRAY_BUFFER, new Uint8Array(serie(16)), gl.STATIC_DRAW);
    gl.getBufferSubData(gl.ARRAY_BUFFER, 4, U8, 2000, 8);
    sinErrores(gl);
    igual(U8.slice(1999, 2009), [0, ...serie(8, 29), 0]);
  },
  "webgl2: texImage2D, texSubImage2D y readPixels"() {
    const gl = contexto(2);
    conTextura(gl);
    U8.set(serie(64), 3000);
    gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, 2, 2, 0, gl.RGBA, gl.UNSIGNED_BYTE, U8, 3000);
    sinErrores(gl);
    igual(leer(gl, 2, 2), serie(16));
    gl.texSubImage2D(gl.TEXTURE_2D, 0, 1, 1, 1, 1, gl.RGBA, gl.UNSIGNED_BYTE, U8, 3020);
    sinErrores(gl);
    igual(leer(gl, 2, 2), [...serie(12), ...serie(4, 141)]);
    gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, 2, 2, 0, gl.RGBA, gl.UNSIGNED_BYTE, U8.subarray(3004, 3020));
    igual(leer(gl, 2, 2), serie(16, 29));
    gl.readPixels(0, 0, 2, 2, gl.RGBA, gl.UNSIGNED_BYTE, U8, 5000);
    sinErrores(gl);
    igual(U8.slice(4999, 5017), [0, ...serie(16, 29), 0]);
    gl.readPixels(0, 0, 2, 1, gl.RGBA, gl.UNSIGNED_BYTE, U8.subarray(6000, 6008));
    igual(U8.slice(5999, 6009), [0, ...serie(8, 29), 0]);
    gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, 2, 2, 0, gl.RGBA, gl.UNSIGNED_BYTE, U8.subarray(0, 15));
    igual(gl.getError(), gl.INVALID_OPERATION);
  },
  "webgl2: texturas con UNPACK_ROW_LENGTH"() {
    const gl = contexto(2);
    conTextura(gl);
    U8.set(serie(64), 3000);
    gl.pixelStorei(gl.UNPACK_ROW_LENGTH, 4);
    gl.pixelStorei(gl.UNPACK_SKIP_PIXELS, 1);
    gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, 2, 2, 0, gl.RGBA, gl.UNSIGNED_BYTE, U8, 3000);
    sinErrores(gl);
    igual(leer(gl, 2, 2), [...serie(8, 29), ...serie(8, 141)]);
  },
  "webgl2: texImage3D y texSubImage3D"() {
    const gl = contexto(2);
    const textura = gl.createTexture();
    gl.bindTexture(gl.TEXTURE_2D_ARRAY, textura);
    U8.set(serie(64), 3000);
    gl.texImage3D(gl.TEXTURE_2D_ARRAY, 0, gl.RGBA8, 1, 1, 2, 0, gl.RGBA, gl.UNSIGNED_BYTE, U8, 3000);
    gl.texSubImage3D(gl.TEXTURE_2D_ARRAY, 0, 0, 0, 0, 1, 1, 1, gl.RGBA, gl.UNSIGNED_BYTE, U8, 3020);
    sinErrores(gl);
    gl.bindFramebuffer(gl.FRAMEBUFFER, gl.createFramebuffer());
    const capa = n => {
      gl.framebufferTextureLayer(gl.FRAMEBUFFER, gl.COLOR_ATTACHMENT0, textura, 0, n);
      const salida = new Uint8Array(4);
      gl.readPixels(0, 0, 1, 1, gl.RGBA, gl.UNSIGNED_BYTE, salida);
      return Array.from(salida);
    };
    igual([capa(0), capa(1)], [serie(4, 141), serie(4, 29)]);
    gl.texImage3D(gl.TEXTURE_2D_ARRAY, 0, gl.RGBA8, 1, 1, 2, 0, gl.RGBA, gl.UNSIGNED_BYTE,
      U8.subarray(3000, 3008));
    sinErrores(gl);
  },
  "webgl2: texturas comprimidas"() {
    const gl = contexto(2);
    const s3tc = gl.getExtension("WEBGL_compressed_texture_s3tc");
    if (!s3tc) return;
    conTextura(gl);
    const tipo = s3tc.COMPRESSED_RGBA_S3TC_DXT1_EXT;
    gl.compressedTexImage2D(gl.TEXTURE_2D, 0, tipo, 4, 4, 0, U8, 3000, 8);
    gl.compressedTexSubImage2D(gl.TEXTURE_2D, 0, 0, 0, 4, 4, tipo, U8.subarray(0, 8));
    gl.bindTexture(gl.TEXTURE_2D_ARRAY, gl.createTexture());
    gl.compressedTexImage3D(gl.TEXTURE_2D_ARRAY, 0, tipo, 4, 4, 2, 0, U8, 3000, 16);
    gl.compressedTexSubImage3D(gl.TEXTURE_2D_ARRAY, 0, 0, 0, 1, 4, 4, 1, tipo, U8, 3000, 8);
    sinErrores(gl);
  },
  "webgl2: uniformes"() {
    const gl = contexto(2);
    const p = programa(gl, `#version 300 es
      uniform vec4 f; uniform mat4 m; uniform ivec2 i; uniform uvec3 u;
      void main() { gl_Position = m * f + vec4(i, u.xy) + vec4(u.z); }`, `#version 300 es
      precision mediump float; out vec4 c; void main() { c = vec4(1); }`);
    const lugar = n => gl.getUniformLocation(p, n);
    for (let i = 0; i < 16; i++) F32[500 + i] = i + 0.5;
    I32.set([-3, 9], 600);
    U32.set([1, 2, 4000000000], 700);
    gl.uniform4fv(lugar("f"), F32, 501, 4);
    gl.uniformMatrix4fv(lugar("m"), false, F32, 500, 16);
    gl.uniform2iv(lugar("i"), I32, 600, 2);
    gl.uniform3uiv(lugar("u"), U32.subarray(700, 703));
    sinErrores(gl);
    igual(gl.getUniform(p, lugar("f")), [1.5, 2.5, 3.5, 4.5]);
    igual(gl.getUniform(p, lugar("m")), F32.slice(500, 516));
    igual(gl.getUniform(p, lugar("i")), [-3, 9]);
    igual(gl.getUniform(p, lugar("u")), [1, 2, 4000000000]);
    gl.uniform4fv(lugar("f"), F32, F32.length - 2, 4);
    igual(gl.getError(), gl.INVALID_VALUE);
  },
  "webgl2: clearBuffer"() {
    const gl = contexto(2);
    F32.set([1, 0, 1, 1], 300);
    I32[400] = 5;
    gl.clearBufferfv(gl.COLOR, 0, F32, 300);
    gl.clearBufferiv(gl.STENCIL, 0, I32, 400);
    sinErrores(gl);
    const salida = new Uint8Array(4);
    gl.readPixels(0, 0, 1, 1, gl.RGBA, gl.UNSIGNED_BYTE, salida);
    igual(salida, [255, 0, 255, 255]);
    gl.clearBufferuiv(gl.COLOR, 0, U32, 300);
    igual(gl.getError(), gl.INVALID_OPERATION);
  },
  "webgl2: atributos"() {
    const gl = contexto(2);
    F32.set([1, 2, 3, 4], 300);
    I32.set([-1, -2, -3, -4], 400);
    gl.vertexAttrib4fv(1, F32.subarray(300, 304));
    igual(gl.getVertexAttrib(1, gl.CURRENT_VERTEX_ATTRIB), [1, 2, 3, 4]);
    gl.vertexAttribI4iv(1, I32.subarray(400, 404));
    igual(gl.getVertexAttrib(1, gl.CURRENT_VERTEX_ATTRIB), [-1, -2, -3, -4]);
    gl.vertexAttribI4uiv(1, U32.subarray(0, 4));
    gl.vertexAttrib4fv(1, F32.subarray(300, 303));
    igual(gl.getError(), gl.INVALID_VALUE);
  },
  "webgl2: DataView"() {
    const gl = contexto(2);
    for (const bufer of [new ArrayBuffer(16), compartido]) {
      const vista = new DataView(bufer, 0, 16);
      vista.setUint8(3, 77);
      gl.bindBuffer(gl.ARRAY_BUFFER, gl.createBuffer());
      gl.bufferData(gl.ARRAY_BUFFER, vista, gl.STATIC_DRAW, 2, 4);
      gl.bufferSubData(gl.ARRAY_BUFFER, 0, vista, 3, 1);
      const salida = new DataView(new ArrayBuffer(4));
      gl.getBufferSubData(gl.ARRAY_BUFFER, 0, salida, 1, 2);
      sinErrores(gl);
      igual([0, 1, 2, 3].map(i => salida.getUint8(i)), [0, 77, 77, 0]);
      gl.readPixels(0, 0, 1, 1, gl.RGBA, gl.UNSIGNED_BYTE, vista, 0);
      igual(gl.getError(), gl.INVALID_OPERATION);
    }
  },

  "webgl1: búferes, texturas y readPixels"() {
    const gl = contexto(1);
    U8.set(serie(64), 3000);
    gl.bindBuffer(gl.ARRAY_BUFFER, gl.createBuffer());
    gl.bufferData(gl.ARRAY_BUFFER, compartido, gl.STATIC_DRAW);
    gl.bufferData(gl.ARRAY_BUFFER, U8.subarray(3000, 3064), gl.STATIC_DRAW);
    gl.bufferSubData(gl.ARRAY_BUFFER, 0, F32.subarray(0, 4));
    conTextura(gl);
    gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, 2, 2, 0, gl.RGBA, gl.UNSIGNED_BYTE, U8.subarray(3000));
    gl.texSubImage2D(gl.TEXTURE_2D, 0, 1, 1, 1, 1, gl.RGBA, gl.UNSIGNED_BYTE, U8.subarray(3020));
    sinErrores(gl);
    igual(leer(gl, 2, 2), [...serie(12), ...serie(4, 141)]);
    gl.readPixels(0, 0, 2, 2, gl.RGBA, gl.UNSIGNED_BYTE, U8.subarray(5000, 5016));
    sinErrores(gl);
    igual(U8.slice(4999, 5017), [0, ...serie(12), ...serie(4, 141), 0]);
  },
  "webgl1: uniformes y atributos"() {
    const gl = contexto(1);
    const p = programa(gl, `uniform vec4 f; uniform ivec2 i; attribute vec3 a;
      void main() { gl_Position = f + vec4(a, 1) + vec4(i, i); }`, "void main() {}");
    F32.set([1, 2, 3, 4], 300);
    I32.set([-3, 9], 600);
    gl.uniform4fv(gl.getUniformLocation(p, "f"), F32.subarray(300, 304));
    gl.uniform2iv(gl.getUniformLocation(p, "i"), I32.subarray(600, 602));
    gl.vertexAttrib3fv(1, F32.subarray(300, 303));
    sinErrores(gl);
    igual(gl.getUniform(p, gl.getUniformLocation(p, "f")), [1, 2, 3, 4]);
    igual(gl.getUniform(p, gl.getUniformLocation(p, "i")), [-3, 9]);
    igual(gl.getVertexAttrib(1, gl.CURRENT_VERTEX_ATTRIB), [1, 2, 3, 1]);
  },

  "indexedDB: claves"() {
    U8.set([1, 2, 3], 200);
    igual(indexedDB.cmp(U8.subarray(200, 203), new Uint8Array([1, 2, 3])), 0);
    igual(indexedDB.cmp([new DataView(compartido, 200, 2)], [new Uint8Array([1, 3])]), -1);
    igual(indexedDB.cmp(compartido, new Uint8Array([9])), -1);
  },
  "structuredClone"() {
    // Sin aislamiento entre orígenes no se puede compartir con nadie: basta con no caerse.
    for (const algo of [compartido, U8.subarray(0, 4)]) {
      try { structuredClone(algo); } catch (e) { igual(e.name, "DataCloneError"); }
    }
  },

  async "rechaza: Blob y File"() {
    await rechaza(() => new Blob([U8.subarray(0, 4)]));
    await rechaza(() => new Blob([compartido]));
    await rechaza(() => new File(["a", new DataView(compartido, 0, 4)], "x"));
  },
  async "rechaza: cuerpos de fetch"() {
    const cuerpo = { method: "POST", body: U8.subarray(0, 4) };
    await rechaza(() => fetch("/eco", cuerpo));
    await rechaza(() => new Request("/eco", cuerpo));
    await rechaza(() => new Response(U8.subarray(0, 4)));
    await rechaza(() => new Response(compartido));
    await rechaza(() => navigator.sendBeacon("/eco", U8.subarray(0, 4)));
  },
  async "rechaza: XMLHttpRequest"() {
    for (const algo of [U8.subarray(0, 4), compartido, new DataView(compartido, 0, 4)]) {
      const x = new XMLHttpRequest();
      x.open("POST", "/eco");
      await rechaza(() => x.send(algo));
    }
  },
  async "rechaza: crypto"() {
    await rechaza(() => crypto.getRandomValues(U8.subarray(0, 4)));
    if (crypto.subtle) {
      await rechaza(() => crypto.subtle.digest("SHA-256", U8.subarray(0, 4)));
      await rechaza(() => crypto.subtle.digest("SHA-256", compartido));
      const clave = await crypto.subtle.generateKey({ name: "AES-GCM", length: 128 }, false, ["encrypt"]);
      await rechaza(() => crypto.subtle.encrypt(
        { name: "AES-GCM", iv: U8.subarray(0, 12) }, clave, new Uint8Array(1)));
    }
  },
  async "rechaza: SourceBuffer.appendBuffer"() {
    const medios = new MediaSource();
    const video = document.createElement("video");
    video.muted = true;
    const abierto = new Promise(r => medios.onsourceopen = r);
    video.src = URL.createObjectURL(medios);
    await abierto;
    const b = medios.addSourceBuffer('video/mp4; codecs="avc1.42E01E"');
    await rechaza(() => b.appendBuffer(U8.subarray(0, 4)));
    await rechaza(() => b.appendBuffer(compartido));
  },
  async "rechaza: FontFace, ImageData y AudioBuffer"() {
    await rechaza(() => { const f = new FontFace("x", U8.subarray(0, 4)); return f.loaded; });
    await rechaza(() => new ImageData(new Uint8ClampedArray(compartido, 0, 4), 1, 1));
    const audio = new AudioBuffer({ length: 4, sampleRate: 44100 });
    await rechaza(() => audio.copyToChannel(F32.subarray(0, 4), 0));
    await rechaza(() => audio.copyFromChannel(F32.subarray(0, 4), 0));
  },
  async "rechaza: compresión"() {
    for (const s of [new CompressionStream("gzip"), new DecompressionStream("gzip")]) {
      s.readable.cancel().catch(() => {});
      const otro = new s.constructor("gzip");
      otro.readable.getReader().read().catch(() => {});
      await rechaza(() => otro.writable.getWriter().write(U8.subarray(0, 4)));
    }
  },
  async "rechaza: analizador de audio"() {
    const c = new OfflineAudioContext(1, 128, 44100);
    const a = c.createAnalyser();
    await rechaza(() => a.getFloatFrequencyData(F32.subarray(0, 4)));
    await rechaza(() => a.getByteTimeDomainData(U8.subarray(0, 4)));
  },

  async "sin compartir: todo sigue igual"() {
    const bytes = new Uint8Array([72, 105]);
    igual(await new Blob([bytes, bytes.buffer, new DataView(bytes.buffer, 1)]).text(), "HiHii");
    igual(await new Response(bytes).text(), "Hi");
    igual(new TextDecoder().decode(bytes.buffer), "Hi");
    igual(crypto.getRandomValues(bytes) === bytes, true);
    const x = new XMLHttpRequest();
    x.open("POST", "/eco");
    x.send(bytes);
    const gl = contexto(2);
    conTextura(gl);
    const grande = new Uint8Array(4096);
    grande.set(serie(16), 3000);
    gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, 2, 2, 0, gl.RGBA, gl.UNSIGNED_BYTE, grande, 3000);
    igual(leer(gl, 2, 2), serie(16));
    structuredClone(bytes.buffer, { transfer: [bytes.buffer] });
    igual(new TextDecoder().decode(bytes), "");
    gl.bindBuffer(gl.ARRAY_BUFFER, gl.createBuffer());
    gl.bufferData(gl.ARRAY_BUFFER, bytes, gl.STATIC_DRAW);
    sinErrores(gl);
  },
};
