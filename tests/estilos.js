const espera = (ms) => new Promise((bien) => setTimeout(bien, ms));
const fotograma = () => new Promise((bien) => requestAnimationFrame(() => requestAnimationFrame(bien)));

const zona = document.body.appendChild(document.createElement("div"));
const $ = (selector) => zona.querySelector(selector);
const color = (e, pseudo) => getComputedStyle(e, pseudo).color;
const SI = "rgb(1, 0, 0)";
const NO = "rgb(0, 0, 0)";

/** Pone `html`, mira el color de `#x`, hace `cambio` y lo mira otra vez. */
function mira(regla, html, cambio, caja = "p") {
  zona.innerHTML = `<style>${caja} { color: ${NO} } ${regla} { color: ${SI} }</style><section>${html}</section>`;
  const x = $("#x");
  const antes = color(x);
  cambio($("section"));
  return [antes, color(x)];
}
const parrafo = (d) => d.append(document.createElement("p"));

const casos = {
  "la posicion se vuelve a contar"() {
    igual(mira("p:nth-last-child(2)", "<p id=x></p><p></p>", parrafo), [SI, NO]);
    igual(mira("p:only-child", "<p id=x></p>", parrafo), [SI, NO]);
    igual(mira("p:last-of-type", "<p id=x></p>", parrafo), [SI, NO]);
    igual(mira("p:nth-child(2)", "<p></p><p></p><p id=x></p>", (d) => d.firstChild.remove()), [NO, SI]);
    igual(mira("p:nth-child(1 of .y)", "<p class=y></p><p id=x class=y></p>", (d) => d.firstChild.remove()), [NO, SI]);
  },
  "tambien para lo que hay dentro"() {
    igual(mira("p:nth-last-child(2) b", "<p><b id=x></b></p><p></p>", parrafo, "b"), [SI, NO]);
    igual(mira("i + p b", "<i></i><p><b id=x></b></p>", (d) => d.firstChild.remove(), "b"), [SI, NO]);
    igual(mira("p:last-child b", "<p><b id=x></b></p>", parrafo, "b"), [SI, NO]);
  },
  "vacio o con algo dentro"() {
    igual(mira("i:empty + p", "<i></i><p id=x></p>", (d) => d.firstChild.append("x")), [SI, NO]);
    igual(mira("i:empty + p", "<i>x</i><p id=x></p>", (d) => { d.firstChild.firstChild.data = ""; }), [NO, SI]);
    igual(mira("section:has(i:empty) p", "<i></i><p id=x></p>", (d) => d.firstChild.append("x")), [SI, NO]);
  },
  "los hijos de un shadow root"() {
    zona.innerHTML = "<div id=a></div>";
    const raiz = $("#a").attachShadow({ mode: "open" });
    raiz.innerHTML = `<style>p { color: ${NO} } p:last-child { color: ${SI} }</style><p id=x></p>`;
    const x = raiz.querySelector("#x");
    const antes = color(x);
    parrafo(raiz);
    igual([antes, color(x)], [SI, NO]);
  },
  "has con hijos que llegan y se van"() {
    const pon = (d) => d.firstChild.append(document.createElement("b"));
    igual(mira("section:has(b) p", "<i></i><p id=x></p>", pon), [NO, SI]);
    igual(mira("section:has(b) p", "<i><b></b></i><p id=x></p>", (d) => $("b").remove()), [SI, NO]);
    igual(mira("i:has(b) + p", "<i></i><p id=x></p>", pon), [NO, SI]);
    igual(mira("section:has(i:first-child) p", "<i></i><p id=x></p>",
      (d) => d.prepend(document.createElement("b"))), [SI, NO]);
  },
  "has con lo que no se ve"() {
    const html = "<div style='display: none'><i></i></div><p id=x></p>";
    igual(mira("section:has(i.z) p", html, (d) => { d.querySelector("i").className = "z"; }), [NO, SI]);
    igual(mira("p:has(+ p.z)", "<p id=x></p><p></p>", (d) => { d.lastChild.className = "z"; }), [NO, SI]);
  },
  "scope con y sin limites"() {
    zona.innerHTML = `<style>i { color: ${NO} } @scope (.s) to (.t) { i { color: ${SI} } }</style>
      <div class=s><i></i><div class=t><i></i></div></div><i></i>`;
    igual([...zona.querySelectorAll("i")].map((e) => color(e)), [SI, NO, NO]);
    const regla = $("style").sheet.cssRules[1];
    igual([regla.constructor.name, regla.start, regla.end, regla.cssRules.length], ["CSSScopeRule", ".s", ".t", 1]);
    zona.innerHTML = `<style>i { color: ${NO} }</style>
      <div><style>@scope { :scope { z-index: 7 } i { color: ${SI} } }</style><i></i></div><i></i>`;
    igual([...zona.querySelectorAll("i")].map((e) => color(e)), [SI, NO]);
    igual(getComputedStyle($("div")).zIndex, "7");
  },
  async "starting-style: lo que aparece empieza en otro sitio"() {
    zona.innerHTML = `<style>
      #a, #a::before { transition: margin-left 1s linear; margin-left: 100px }
      #a::before { content: "x" }
      #a.no { display: none }
      @starting-style { #a, #a::before { margin-left: 0 } }</style><div id=a class=no></div>`;
    const a = $("#a");
    const margen = (pseudo) => parseFloat(getComputedStyle(a, pseudo).marginLeft);
    margen();
    a.className = "";
    igual([margen(), margen("::before")], [0, 0]);
    igual(a.getAnimations({ subtree: true }).length, 2);
    await espera(500);
    const medio = [margen(), margen("::before")];
    if (medio.some((x) => x < 20 || x > 95)) throw new Error(`a medias está en ${medio}`);
    await espera(900);
    igual([margen(), margen("::before")], [100, 100]);
    // Sin aparecer de nuevo no vuelve a empezar.
    a.style.color = "red";
    igual(margen(), 100);
    const regla = $("style").sheet.cssRules[3];
    igual([regla.constructor.name, regla.cssRules.length], ["CSSStartingStyleRule", 1]);
  },
  "valores calculados de las transformaciones"() {
    zona.innerHTML = "<div id=a style='width: 100px; height: 40px; border: 5px solid'></div>";
    const estilo = $("#a").style;
    const de = (nombre, valor) => { estilo[nombre] = valor; return getComputedStyle($("#a"))[nombre]; };
    igual(de("transform", "rotateY(0deg) translateZ(0)"), "matrix(1, 0, 0, 1, 0, 0)");
    igual(de("transform", "translate3d(1px, 2px, 3px)"), "matrix3d(1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 1, 2, 3, 1)");
    igual(de("transformOrigin", "50% 100%"), "55px 50px");
    igual(de("transformOrigin", "0 0 4px"), "0px 0px 4px");
    igual(de("perspectiveOrigin", "0 50%"), "0px 25px");
  },
  "animar desde el valor heredado"() {
    zona.innerHTML = "<div style='margin-left: 30px'><p id=x style='margin: 0'></p></div>";
    const animacion = $("#x").animate({ marginLeft: ["inherit", "50px"] }, 100);
    animacion.pause();
    animacion.currentTime = 50;
    igual(getComputedStyle($("#x")).marginLeft, "40px");
  },
  async "las hojas importadas se ven y se cambian"() {
    zona.innerHTML = "<p id=importada></p>";
    const hoja = document.createElement("style");
    hoja.textContent = "@import '/importada.css' screen;";
    const lista = new Promise((bien) => { hoja.onload = bien; });
    zona.append(hoja);
    await lista;
    const regla = hoja.sheet.cssRules[0];
    const importada = regla.styleSheet;
    igual([regla.href, regla.media.mediaText, importada.href], ["/importada.css", "screen", `${location.origin}/importada.css`]);
    igual([importada === regla.styleSheet, importada.media === regla.media], [true, true]);
    igual([importada.ownerRule === regla, importada.parentStyleSheet === hoja.sheet, importada.ownerNode], [true, true, null]);
    igual([hoja.sheet.ownerRule, hoja.sheet.parentStyleSheet], [null, null]);
    igual(color($("#importada")), "rgb(1, 2, 3)");
    importada.insertRule("#importada { color: rgb(4, 5, 6) }", 1);
    igual([importada.cssRules.length, color($("#importada"))], [2, "rgb(4, 5, 6)"]);
    regla.media.mediaText = "print";
    igual(color($("#importada")) === "rgb(4, 5, 6)", false);
    hoja.sheet.deleteRule(0);
    igual([importada.ownerRule, importada.parentStyleSheet], [null, null]);
  },
  async "autofocus: el primero que se puede y solo una vez"() {
    zona.innerHTML = "<input autofocus disabled><input id=x autofocus><input autofocus>";
    await fotograma();
    igual(document.activeElement === $("#x"), true);
    $("#x").blur();
    zona.innerHTML = "<input autofocus>";
    await fotograma();
    igual(document.activeElement === document.body, true);
  },
};
