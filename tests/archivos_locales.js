// `LOCAL` es la carpeta de los archivos de prueba, como dirección `file:`.
const espera = (ms) => new Promise((listo) => setTimeout(listo, ms));

/** Añade el elemento y dice si ha cargado. Si no contesta en tres segundos, no ha cargado. */
function carga(elemento, bien = "load") {
  return Promise.race([
    espera(3000).then(() => false),
    new Promise((listo) => {
      elemento.addEventListener(bien, () => listo(true));
      elemento.addEventListener("error", () => listo(false));
      document.body.append(elemento);
    }),
  ]);
}

const crea = (nombre, propiedades) => Object.assign(document.createElement(nombre), propiedades);

/** Las páginas del disco saludan a quien las abre. */
function saludo() {
  return Promise.race([
    espera(1500).then(() => false),
    new Promise((listo) => addEventListener("message", (e) => e.data === "local" && listo(true))),
  ]);
}

const casos = {
  async "una imagen"() {
    igual(await carga(crea("img", { src: LOCAL + "imagen.svg" })), false);
  },
  async "una imagen por la red de Windows"() {
    const red = LOCAL.replace(/^file:\/\/\/([a-z]):/i, "file://127.0.0.1/$1$");
    igual(await carga(crea("img", { src: red + "imagen.svg" })), false);
  },
  async "un script"() {
    igual(await carga(crea("script", { src: LOCAL + "dato.js" })), false);
    igual(typeof window.datoLocal, "undefined");
  },
  async "un módulo"() {
    let error = null;
    try { await import(LOCAL + "modulo.js"); } catch (e) { error = e; }
    igual(error !== null, true);
  },
  async "una hoja de estilos"() {
    const hoja = crea("link", { rel: "stylesheet", href: LOCAL + "hoja.css" });
    await carga(hoja);
    igual(getComputedStyle(document.body).marginTop === "77px", false);
  },
  async "una hoja importada desde otra"() {
    document.body.append(crea("style", { textContent: `@import url("${LOCAL}hoja.css");` }));
    await espera(800);
    igual(getComputedStyle(document.body).marginTop === "77px", false);
  },
  async "un sonido"() {
    igual(await carga(crea("audio", { src: LOCAL + "sonido.wav", muted: true }), "loadedmetadata"), false);
  },
  async "fetch"() {
    await rechaza(() => fetch(LOCAL + "dato.js"));
  },
  async "un marco"() {
    const llega = saludo();
    document.body.append(crea("iframe", { src: LOCAL + "pagina.html" }));
    igual(await llega, false);
  },
  async "un marco vacío que se lleva al disco"() {
    const marco = crea("iframe", {});
    document.body.append(marco);
    await espera(200);
    const llega = saludo();
    try { marco.contentWindow.location = LOCAL + "pagina.html"; } catch {}
    igual(await llega, false);
  },
  async "una ventana nueva que se lleva al disco"() {
    const llega = saludo();
    const ventana = open("about:blank");
    if (!ventana) throw new Error("no se ha abierto la ventana");
    await espera(300);
    try { ventana.location = LOCAL + "pagina.html"; } catch {}
    igual(await llega, false);
    ventana.close();
  },
};
