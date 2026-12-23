const espera = (elemento) => new Promise((listo) => {
  elemento.onload = () => listo("carga");
  elemento.onerror = () => listo("error");
  document.body.append(elemento);
});
const guion = async (src) => {
  window.cargado = false;
  return [await espera(Object.assign(document.createElement("script"), { src })), window.cargado];
};
const imagen = (src) => espera(Object.assign(document.createElement("img"), { src }));
const otro = `http://${location.hostname === "localhost" ? "127.0.0.1" : "localhost"}:${location.port}`;

const casos = {
  async "un script de la lista no se carga"() {
    igual(await guion("/anuncio.js?1"), ["error", false]);
  },
  async "las excepciones de la lista sí"() {
    igual(await guion("/anuncio.js?permitido"), ["carga", true]);
    igual(await guion("/normal.js"), ["carga", true]);
  },
  async "la misma imagen, propia o ajena"() {
    igual(await imagen("/ajena.svg"), "carga");
    igual(await imagen(`${otro}/ajena.svg`), "error");
    igual(await imagen(`${otro}/buena.svg`), "carga");
  },
  async "fetch falla como sin conexión"() {
    await rechaza(() => fetch("/contador?1"));
    igual((await fetch("/normal.js")).ok, true);
  },
  async "un marco se queda en blanco, sin página de error"() {
    const marco = Object.assign(document.createElement("iframe"), { src: "/marco-anuncio.html" });
    igual(await espera(marco), "carga");
    igual(marco.contentDocument.body.childNodes.length, 0);
    const bueno = Object.assign(document.createElement("iframe"), { src: "/marco.html" });
    igual(await espera(bueno), "carga");
    igual(bueno.contentDocument.body.textContent, "marco");
  },
  async "lo que pide un marco ajeno cuenta como suyo"() {
    // Dentro del marco, la imagen es de su propio sitio.
    const marco = Object.assign(document.createElement("iframe"), { src: `${otro}/marco-imagen` });
    const llega = new Promise((listo) => addEventListener("message", (e) => listo(e.data), { once: true }));
    document.body.append(marco);
    igual(await llega, "carga");
  },
};
