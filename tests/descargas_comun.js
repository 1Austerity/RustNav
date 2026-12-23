// La prueba pulsa la página cada poco. Entre dos descargas tienen que pasar tres segundos: antes, la
// segunda necesita el permiso del usuario.
const pulsacion = () => new Promise((bien) => addEventListener("click", bien, { once: true, capture: true }));
const espera = (ms) => new Promise((bien) => setTimeout(bien, ms));

async function turno() {
  await espera(3100);
  await pulsacion();
}

function enlace(href, nombre, resto = {}) {
  const a = Object.assign(document.createElement("a"), { href, ...resto });
  if (nombre !== undefined) a.download = nombre;
  document.body.append(a);
  a.click();
}

function marco(resto) {
  const iframe = Object.assign(document.createElement("iframe"), resto);
  // Lejos de donde pulsa la prueba.
  iframe.style = "position: absolute; top: 300px";
  document.body.append(iframe);
  return iframe;
}

