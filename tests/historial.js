const espera = (ms) => new Promise((bien) => setTimeout(bien, ms));
document.body.innerHTML += '<div style="height:3000px"></div><p id=lejos>lejos</p><div style="height:3000px"></div>';

const avisos = [];
addEventListener("popstate", (e) => avisos.push(["popstate", location.hash, e.state]));
addEventListener("hashchange", (e) => avisos.push(["hashchange", new URL(e.newURL).hash]));
const toma = () => avisos.splice(0);

/** Va atrás o adelante y espera a que la página lo sepa. */
async function mueve(pasos) {
  const llega = new Promise((bien) => addEventListener("popstate", bien, { once: true }));
  history.go(pasos);
  await llega;
  await espera(50);
}

const casos = {
  async "un enlace a una parte de la pagina avisa"() {
    // Hasta que la página termina de cargar, un cambio de `#` sustituye la entrada.
    if (document.readyState !== "complete") await new Promise((bien) => addEventListener("load", bien));
    await espera(10);
    history.pushState({ x: 1 }, "", "#");
    toma();
    location.hash = "#uno";
    igual([history.state, toma()], [null, [["popstate", "#uno", null]]]);
    await espera(50);
    igual(toma(), [["hashchange", "#uno"]]);
    await mueve(-1);
    igual([history.state, toma()], [{ x: 1 }, [["popstate", "", { x: 1 }], ["hashchange", ""]]]);
  },
  async "el estado puede llevar imagenes, archivos y rectangulos"() {
    const estado = { imagen: new ImageData(2, 1), archivo: new File(["hola"], "a.txt"), caja: new DOMRect(1, 2, 3, 4), error: new DOMException("x", "AbortError") };
    estado.imagen.data[0] = 7;
    estado.vuelta = estado;
    history.pushState(estado, "", "#objetos");
    history.pushState(null, "", "#otro");
    await mueve(-1);
    const { imagen, archivo, caja, error, vuelta } = history.state;
    igual([imagen.data[0], archivo.name, await archivo.text(), caja.right, error.name, vuelta === history.state],
      [7, "a.txt", "hola", 4, "AbortError", true]);
  },
  async "replaceState cambia la entrada actual"() {
    history.pushState("a", "", "#a");
    history.pushState("b", "", "#b");
    history.replaceState("b2", "", "#b2");
    history.pushState("c", "", "#c");
    await mueve(-1);
    igual([history.state, location.hash], ["b2", "#b2"]);
    await mueve(-1);
    igual([history.state, location.hash], ["a", "#a"]);
    history.replaceState("a2", "", "#a2");
    await mueve(1);
    igual([history.state, location.hash], ["b2", "#b2"]);
    await mueve(-1);
    igual([history.state, location.hash], ["a2", "#a2"]);
  },
  async "al volver, la pagina esta donde estaba"() {
    history.pushState(null, "", "#");
    scrollTo(0, 700);
    location.hash = "#lejos";
    igual([scrollY > 2500, document.querySelector(":target")?.id], [true, "lejos"]);
    await mueve(-1);
    igual([scrollY, document.querySelector(":target")], [700, null]);
    await mueve(1);
    igual([scrollY > 2500, document.querySelector(":target")?.id], [true, "lejos"]);
  },
  async "scrollRestoration manual no mueve la pagina"() {
    history.pushState(null, "", "#");
    igual(history.scrollRestoration, "auto");
    history.scrollRestoration = "otra cosa";
    igual(history.scrollRestoration, "auto");
    history.scrollRestoration = "manual";
    scrollTo(0, 300);
    history.pushState(null, "", "#m");
    scrollTo(0, 900);
    await mueve(-1);
    igual([scrollY, history.scrollRestoration], [900, "manual"]);
    history.scrollRestoration = "auto";
  },
};
