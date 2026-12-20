// Casos de indices.rs.
let cuenta = 0;

// Abre una base nueva, la prepara y cuenta cómo acaba.
function crear(preparar) {
  return new Promise(listo => {
    const peticion = indexedDB.open(`indices-${location.pathname}-${Date.now()}-${cuenta++}`, 1);
    let motivo = null;
    peticion.onupgradeneeded = () => {
      const { result: base, transaction } = peticion;
      transaction.onabort = () => { motivo = transaction.error?.name; };
      preparar(base.createObjectStore("s"), base);
    };
    peticion.onsuccess = () => listo({ base: peticion.result, error: null });
    peticion.onerror = () => listo({ base: null, error: peticion.error.name, motivo });
  });
}

function pedir(peticion) {
  return new Promise((bien, mal) => {
    peticion.onsuccess = () => bien(peticion.result);
    peticion.onerror = e => { e.preventDefault(); mal(peticion.error); };
  });
}

const casos = {
  async "claves repetidas: se deshace todo"() {
    const { error, motivo } = await crear(s => {
      s.add({ a: 1 }, 1);
      s.add({ a: 1 }, 2);
      s.createIndex("i", "a", { unique: true });
    });
    igual([error, motivo], ["AbortError", "ConstraintError"]);
  },
  async "repetidas entre muchos registros"() {
    const { error, motivo } = await crear(s => {
      for (let n = 0; n < 300; n++) s.add({ a: n === 299 ? 5 : n }, n);
      s.createIndex("i", "a", { unique: true });
    });
    igual([error, motivo], ["AbortError", "ConstraintError"]);
  },
  async "sin repetir: funciona y sigue vigilando"() {
    const { base, error } = await crear(s => {
      for (let n = 0; n < 200; n++) s.add({ a: n }, n);
      s.add({ otra: 1 }, "sin clave");
      s.add({ otra: 1 }, "sin clave 2");
      s.createIndex("i", "a", { unique: true });
    });
    igual(error, null);
    const s = base.transaction("s", "readwrite").objectStore("s");
    igual(await pedir(s.index("i").count()), 200);
    igual(await pedir(s.index("i").getKey(150)), 150);
    let fallo = "";
    try { await pedir(s.add({ a: 7 }, "x")); } catch (e) { fallo = e.name; }
    igual(fallo, "ConstraintError");
  },
  async "un registro que se repite a sí mismo no cuenta"() {
    const { error } = await crear(s => {
      s.add({ a: [1, 1, 2] }, 1);
      s.add({ a: [3] }, 2);
      s.createIndex("i", "a", { unique: true, multiEntry: true });
    });
    igual(error, null);
  },
  async "multiEntry repetido entre registros"() {
    const { error, motivo } = await crear(s => {
      s.add({ a: [1, 2] }, 1);
      s.add({ a: [2, 3] }, 2);
      s.createIndex("i", "a", { unique: true, multiEntry: true });
    });
    igual([error, motivo], ["AbortError", "ConstraintError"]);
  },
  async "sin unique se admiten repetidas"() {
    const { base, error } = await crear(s => {
      s.add({ a: 1 }, 1);
      s.add({ a: 1 }, 2);
      s.createIndex("i", "a");
    });
    igual(error, null);
    igual(await pedir(base.transaction("s").objectStore("s").index("i").count(1)), 2);
  },
  "WebGL: programa borrado pero en uso"() {
    const gl = document.createElement("canvas").getContext("webgl2");
    const programa = gl.createProgram();
    const fuentes = [
      [gl.VERTEX_SHADER, "void main() { gl_Position = vec4(0); }"],
      [gl.FRAGMENT_SHADER, "out vec4 c; void main() { c = vec4(1); }"],
    ];
    for (const [tipo, fuente] of fuentes) {
      const s = gl.createShader(tipo);
      gl.shaderSource(s, `#version 300 es\nprecision highp float; ${fuente}`);
      gl.compileShader(s);
      gl.attachShader(programa, s);
    }
    gl.linkProgram(programa);
    gl.useProgram(programa);
    gl.deleteProgram(programa);
    igual(gl.getAttachedShaders(programa).length, 2);
    igual(gl.getError(), 0);
    gl.useProgram(null);
    igual(gl.getAttachedShaders(programa), null);
    igual(gl.getError(), gl.INVALID_VALUE);
  },
};
