const SISTEMA = "com.microsoft.playready";
const AAC = 'audio/mp4; codecs="mp4a.40.2"';
const pedido = (cambios = {}) => [{
  initDataTypes: ["cenc"],
  audioCapabilities: [{ contentType: AAC, robustness: "2000" }],
  ...cambios,
}];

const H264 = 'video/mp4; codecs="avc1.42C00D"';

async function sonido(ruta = "/sonido") {
  const texto = await (await fetch(ruta)).text();
  return Uint8Array.from(texto.match(/../g), (par) => parseInt(par, 16));
}

const suceso = (destino, nombre) =>
  new Promise((listo) => destino.addEventListener(nombre, listo, { once: true }));

/// La caja `pssh` del archivo: lo que la página da a `generateRequest()`.
async function datosDeInicio() {
  const datos = await sonido();
  const en = datos.findIndex((_, n) => String.fromCharCode(...datos.subarray(n, n + 4)) === "pssh") - 4;
  return datos.slice(en, en + new DataView(datos.buffer).getUint32(en));
}

async function nombreDelError(hacer) {
  try { await hacer(); } catch (error) { return error.name; }
  return "ninguno";
}
