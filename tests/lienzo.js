/** Un lienzo nuevo, a la vista porque la dirección del texto sale de los estilos. */
function lienzo(ancho = 100, alto = 50, atributos = {}) {
  document.body.replaceChildren();
  const c = Object.assign(document.createElement("canvas"), { width: ancho, height: alto, ...atributos });
  document.body.append(c);
  return c.getContext("2d");
}
const punto = (x, px, py) => [...x.getImageData(px, py, 1, 1).data];
const cerca = (a, b, margen = 3) => {
  if (a.some((v, i) => Math.abs(v - b[i]) > margen)) throw new Error(`${a} y no ${b}`);
};
const todo = (x) => x.getImageData(0, 0, x.canvas.width, x.canvas.height).data;
/** Cuántos píxeles se notan distintos entre dos lienzos. */
const distintos = (a, b) => {
  const [p, q] = [todo(a), todo(b)];
  let n = 0;
  for (let i = 3; i < p.length; i += 4) if (Math.abs(p[i] - q[i]) > 60) n++;
  return n;
};
const pintados = (x) => todo(x).filter((v, i) => i % 4 === 3 && v > 100).length;
const cuadro = (color, ancho = 10, alto = 10) => {
  const c = new OffscreenCanvas(ancho, alto);
  const x = c.getContext("2d");
  x.fillStyle = color;
  x.fillRect(0, 0, ancho, alto);
  return c;
};

/** Un lienzo WebGL naranja con un cuadro azul abajo a la izquierda, y otro búfer enlazado encima. */
const conWebGL = (tipo, c = new OffscreenCanvas(40, 30)) => {
  const gl = c.getContext(tipo, { preserveDrawingBuffer: true });
  gl.clearColor(1, 0.5, 0, 1);
  gl.clear(gl.COLOR_BUFFER_BIT);
  gl.enable(gl.SCISSOR_TEST);
  gl.scissor(0, 0, 10, 10);
  gl.clearColor(0, 0, 1, 1);
  gl.clear(gl.COLOR_BUFFER_BIT);
  gl.bindTexture(gl.TEXTURE_2D, gl.createTexture());
  gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, 4, 4, 0, gl.RGBA, gl.UNSIGNED_BYTE, null);
  gl.bindFramebuffer(gl.FRAMEBUFFER, gl.createFramebuffer());
  gl.framebufferTexture2D(gl.FRAMEBUFFER, gl.COLOR_ATTACHMENT0, gl.TEXTURE_2D, gl.getParameter(gl.TEXTURE_BINDING_2D), 0);
  return gl;
};
const NARANJA = [255, 128, 0, 255], AZUL = [0, 0, 255, 255];

const casos = {
  async "un lienzo WebGL se copia derecho"() {
    for (const tipo of ["webgl", "webgl2"]) {
      for (const origen of [undefined, Object.assign(document.createElement("canvas"), { width: 40, height: 30 })]) {
        const gl = conWebGL(tipo, tipo === "webgl2" && origen ? origen.cloneNode() : origen), c = gl.canvas;
        const enlazado = gl.getParameter(gl.FRAMEBUFFER_BINDING);
        const mira = (que, fuente) => {
          const x = lienzo(40, 30);
          x.drawImage(fuente, 0, 0);
          try {
            cerca(punto(x, 5, 5), NARANJA);
            cerca(punto(x, 5, 25), AZUL);
            cerca(punto(x, 30, 25), NARANJA);
          } catch (e) { throw new Error(`${tipo}, ${que}: ${e.message}`); }
        };
        mira("drawImage", c);
        mira("createImageBitmap", await createImageBitmap(c));
        const imagen = new Image();
        imagen.src = c.toDataURL ? c.toDataURL() : URL.createObjectURL(await c.convertToBlob());
        await imagen.decode();
        mira("exportado", imagen);
        // De un WebGL a una textura de otro.
        const otro = conWebGL(tipo);
        otro.texImage2D(otro.TEXTURE_2D, 0, otro.RGBA, otro.RGBA, otro.UNSIGNED_BYTE, c);
        const leido = new Uint8Array(4);
        otro.readPixels(5, 5, 1, 1, otro.RGBA, otro.UNSIGNED_BYTE, leido);
        cerca([...leido], NARANJA);
        otro.readPixels(5, 25, 1, 1, otro.RGBA, otro.UNSIGNED_BYTE, leido);
        cerca([...leido], AZUL);
        igual([gl.getParameter(gl.FRAMEBUFFER_BINDING) === enlazado, gl.getError()], [true, 0]);
      }
    }
  },
  async "filter se lee como se escribe"() {
    const x = lienzo();
    igual(x.filter, "none");
    x.filter = "blur(  5px)";
    x.save();
    x.filter = "none";
    x.restore();
    for (const malo of ["blur(10)", "inherit", "", "nada", "blur(2px) nada(1)"]) x.filter = malo;
    igual(x.filter, "blur(  5px)");
    x.filter = "brightness(50%) drop-shadow(1px 2px 3px red)";
    igual(x.filter, "brightness(50%) drop-shadow(1px 2px 3px red)");
    x.reset();
    igual(x.filter, "none");
  },
  async "los filtros de color"() {
    const pinta = (filtro, color) => {
      const x = lienzo();
      x.filter = filtro;
      x.fillStyle = color;
      x.fillRect(0, 0, 100, 50);
      return punto(x, 50, 25);
    };
    cerca(pinta("invert(1)", "#ff8000"), [0, 127, 255, 255]);
    cerca(pinta("brightness(50%)", "#ff8000"), [128, 64, 0, 255]);
    cerca(pinta("contrast(0)", "#ff8000"), [128, 128, 128, 255]);
    cerca(pinta("grayscale(1)", "#ff0000"), [54, 54, 54, 255]);
    cerca(pinta("sepia(1)", "#ffffff"), [255, 255, 239, 255]);
    cerca(pinta("saturate(0)", "#00ff00"), [182, 182, 182, 255]);
    cerca(pinta("hue-rotate(180deg)", "#ff0000"), [0, 109, 109, 255]);
    cerca(pinta("opacity(.5)", "#ff0000"), [255, 0, 0, 128]);
    cerca(pinta("invert(1) brightness(.5)", "#ff0000"), [0, 128, 128, 255]);
    cerca(pinta("invert(1)", "rgb(255 0 0 / 50%)"), [0, 255, 255, 128]);
  },
  async "blur y drop-shadow"() {
    const x = lienzo();
    x.filter = "blur(3px)";
    x.fillRect(40, 15, 20, 20);
    const [fuera, centro, lejos] = [punto(x, 37, 25)[3], punto(x, 50, 25)[3], punto(x, 20, 25)[3]];
    if (!(fuera > 10 && fuera < 128 && centro > 230 && lejos === 0)) throw new Error([fuera, centro, lejos]);
    const y = lienzo();
    y.globalAlpha = 0.5;
    y.filter = "drop-shadow(30px 0 0 lime)";
    y.fillStyle = "red";
    y.scale(2, 2);
    y.fillRect(5, 5, 10, 10);
    cerca(punto(y, 20, 20), [255, 0, 0, 128]);
    cerca(punto(y, 50, 20), [0, 255, 0, 128]);
    igual(punto(y, 35, 20), [0, 0, 0, 0]);
  },
  async "filtros en imagenes, texto, trazos y con sombra"() {
    const x = lienzo();
    x.filter = "invert(1)";
    x.drawImage(cuadro("#ff0000"), 0, 0, 20, 20);
    cerca(punto(x, 10, 10), [0, 255, 255, 255]);
    x.strokeStyle = "#ff0000";
    x.lineWidth = 10;
    x.strokeRect(40, 10, 20, 20);
    cerca(punto(x, 40, 20), [0, 255, 255, 255]);
    x.fillStyle = "#ff0000";
    x.font = "40px sans-serif";
    x.fillText("█", 70, 40);
    cerca(punto(x, 80, 25), [0, 255, 255, 255]);
    // La sombra es la de lo ya filtrado.
    const y = lienzo();
    y.filter = "opacity(0)";
    y.shadowColor = "blue";
    y.shadowOffsetX = 50;
    y.fillRect(0, 0, 50, 50);
    igual(pintados(y), 0);
    y.filter = "invert(1)";
    y.fillRect(0, 0, 50, 50);
    cerca(punto(y, 25, 25), [255, 255, 255, 255]);
    cerca(punto(y, 75, 25), [0, 0, 255, 255]);
  },
  async "un filtro respeta el recorte y la mezcla"() {
    const x = lienzo();
    x.fillStyle = "red";
    x.fillRect(0, 0, 100, 50);
    x.save();
    x.beginPath();
    x.rect(0, 0, 50, 50);
    x.clip();
    x.filter = "brightness(1)";
    x.fillStyle = "lime";
    x.fillRect(0, 0, 100, 50);
    x.restore();
    igual([punto(x, 25, 25), punto(x, 75, 25)], [[0, 255, 0, 255], [255, 0, 0, 255]]);
    x.filter = "brightness(1)";
    x.globalCompositeOperation = "copy";
    x.fillRect(0, 0, 10, 10);
    igual(punto(x, 75, 25), [0, 0, 0, 0]);
  },
  async "leer pixeles cruzando el borde"() {
    const x = lienzo();
    x.fillStyle = "#08f";
    x.fillRect(0, 0, 100, 50);
    const lee = (a, b, c, d, px, py) => [...x.getImageData(a, b, c, d).data.slice((py * c + px) * 4, (py * c + px) * 4 + 4)];
    igual(lee(-10, 10, 20, 20, 0, 0), [0, 0, 0, 0]);
    igual(lee(-10, 10, 20, 20, 9, 19), [0, 0, 0, 0]);
    igual(lee(-10, 10, 20, 20, 10, 0), [0, 136, 255, 255]);
    igual(lee(-10, 10, 20, 20, 19, 19), [0, 136, 255, 255]);
    igual(lee(90, 40, 20, 20, 9, 9), [0, 136, 255, 255]);
    igual(lee(90, 40, 20, 20, 10, 9), [0, 0, 0, 0]);
    igual(lee(90, 40, 20, 20, 9, 10), [0, 0, 0, 0]);
  },
  async "patrones que se repiten en una direccion"() {
    const x = lienzo();
    const cubre = (px, py) => punto(x, px, py)[3] > 0;
    x.fillStyle = x.createPattern(cuadro("red"), "repeat-x");
    x.fillRect(60, 0, 40, 50);
    igual([cubre(95, 5), cubre(95, 15), cubre(50, 5)], [true, false, false]);
    x.reset();
    x.fillStyle = x.createPattern(cuadro("red"), "repeat-y");
    x.translate(20, 0);
    x.fillRect(0, 30, 80, 20);
    igual([cubre(25, 45), cubre(35, 45)], [true, false]);
    x.reset();
    const patron = x.createPattern(cuadro("red"), "no-repeat");
    patron.setTransform(new DOMMatrix([1, 0, 0, 1, 40, 20]));
    x.fillStyle = patron;
    x.fillRect(0, 0, 100, 50);
    igual([cubre(45, 25), cubre(5, 5), cubre(55, 25)], [true, false, false]);
  },
  async "un patron sin repetir borra con copy"() {
    const x = lienzo();
    x.fillRect(0, 0, 100, 50);
    x.globalCompositeOperation = "copy";
    x.fillStyle = x.createPattern(cuadro("red"), "no-repeat");
    x.fillRect(0, 0, 100, 50);
    igual([punto(x, 5, 5), punto(x, 50, 25)], [[255, 0, 0, 255], [0, 0, 0, 0]]);
  },
  async "degradados con transparencia"() {
    const x = lienzo();
    const g = x.createLinearGradient(0, 0, 100, 0);
    g.addColorStop(0, "rgba(255,255,0,0)");
    g.addColorStop(1, "rgba(0,0,255,1)");
    x.fillStyle = g;
    x.fillRect(0, 0, 100, 50);
    cerca(punto(x, 25, 25), [190, 190, 65, 65], 5);
    cerca(punto(x, 75, 25), [62, 62, 192, 192], 5);
    x.reset();
    const nulo = x.createLinearGradient(50, 25, 50, 25);
    nulo.addColorStop(0, "red");
    x.fillStyle = nulo;
    x.font = "80px sans-serif";
    x.fillText("AA", 0, 50);
    igual(pintados(x), 0);
  },
  async "un trazo sin longitud no pinta"() {
    const x = lienzo();
    Object.assign(x, { lineWidth: 40, lineCap: "round", lineJoin: "round" });
    x.moveTo(50, 25);
    x.lineTo(50, 25);
    x.stroke();
    x.closePath();
    x.stroke();
    igual(pintados(x), 0);
    x.beginPath();
    x.moveTo(50, 25);
    x.lineTo(50, 25);
    x.lineTo(60, 25);
    x.stroke();
    igual([punto(x, 40, 25)[3], punto(x, 75, 25)[3], punto(x, 10, 25)[3]], [255, 255, 0]);
  },
  async "dentro o fuera de un camino transformado"() {
    const x = lienzo();
    x.translate(50, 0);
    x.scale(2, 1);
    x.rect(0, 0, 10, 10);
    igual([[55, 5], [69, 5], [71, 5], [45, 5]].map((p) => x.isPointInPath(...p)), [true, true, false, false]);
    x.scale(0, 1);
    igual(x.isPointInPath(50, 5), false);
  },
  async "una fuente no valida no cambia nada"() {
    const x = lienzo();
    x.font = "20px serif";
    for (const mala of ["", "bogus", "inherit", "initial", "10px {bogus}", "var(--x)", "var(--x, 10px serif)", "1em serif; margin: 1px"]) {
      x.font = mala;
      igual(x.font, "20px serif");
    }
  },
  async "ajustes del texto"() {
    const x = lienzo();
    x.font = "40px Arial";
    const ajustes = () => [x.fontKerning, x.fontStretch, x.fontVariantCaps, x.textRendering, x.lang];
    igual(ajustes(), ["auto", "normal", "normal", "auto", "inherit"]);
    const ancho = (t) => x.measureText(t).width;
    const [junto, minusculas] = [ancho("TAWATAVA"), ancho("aaaa")];
    x.fontKerning = "none";
    if (!(ancho("TAWATAVA") > junto)) throw new Error("fontKerning no separa");
    x.fontVariantCaps = "small-caps";
    if (ancho("aaaa") === minusculas) throw new Error("fontVariantCaps no cambia nada");
    for (const caps of ["all-small-caps", "petite-caps", "all-petite-caps", "unicase", "titling-caps"]) {
      x.fontVariantCaps = caps;
      x.fillText("Aa", 0, 40);
    }
    Object.assign(x, { fontStretch: "Expanded", fontKerning: "NONE", textRendering: "optimizeLegibility", lang: "tr" });
    igual(ajustes(), ["none", "normal", "titling-caps", "optimizeLegibility", "tr"]);
    x.letterSpacing = "1ic";
    igual(x.letterSpacing, "1ic");
  },
  async "la direccion sale del lienzo"() {
    const bordes = (x) => {
      const datos = todo(x);
      let [menor, mayor] = [x.canvas.width, -1];
      for (let i = 3; i < datos.length; i += 4) {
        if (datos[i] < 100) continue;
        const columna = ((i - 3) / 4) % x.canvas.width;
        [menor, mayor] = [Math.min(menor, columna), Math.max(mayor, columna)];
      }
      return [menor, mayor];
    };
    const x = lienzo(200, 50, { dir: "rtl" });
    x.font = "30px Arial";
    x.fillText("HH", 100, 40);
    const [menor, mayor] = bordes(x);
    if (!(mayor < 101 && menor > 40)) throw new Error(`rtl: ${[menor, mayor]}`);
    const m = x.measureText("HH");
    if (!(m.actualBoundingBoxLeft > 30 && m.actualBoundingBoxRight <= 0)) throw new Error("measureText no la sigue");
    x.canvas.dir = "ltr";
    x.clearRect(0, 0, 200, 50);
    x.fillText("HH", 100, 40);
    if (!(bordes(x)[0] >= 99)) throw new Error(`ltr: ${bordes(x)}`);
  },
  async "el texto de derecha a izquierda va en su orden"() {
    const pinta = (...trozos) => {
      const x = lienzo(300, 50);
      x.font = "30px Arial";
      let donde = 5;
      for (const t of trozos) {
        x.fillText(t, donde, 35);
        donde += x.measureText(t).width;
      }
      return x;
    };
    const iguales = (a, b) => {
      const n = distintos(a, b);
      if (n > 12) throw new Error(`${n} píxeles distintos`);
    };
    iguales(pinta("אל"), pinta("ל", "א"));
    iguales(pinta("ab אל 12"), pinta("ab ", "12", " ", "ל", "א"));
    if (distintos(pinta("אל"), pinta("א", "ל")) < 30) throw new Error("no distingue el orden");
    // Un acento suelto se pone sobre su letra, y un emoji compuesto es una sola figura.
    iguales(pinta("ábñ"), pinta("a\u0301bn\u0303"));
    const e = lienzo();
    e.font = "30px Arial";
    if (!(e.measureText("👩\u200d🚀").width < e.measureText("👩🚀").width * 0.7)) throw new Error("no junta el emoji");
    // Las letras árabes se enlazan: «لا» es una sola figura, más estrecha que las dos sueltas.
    const x = lienzo();
    x.font = "40px Arial";
    const ancho = (t) => x.measureText(t).width;
    if (!(ancho("لا") < ancho("ل") + ancho("ا"))) throw new Error("no enlaza");
  },
};
