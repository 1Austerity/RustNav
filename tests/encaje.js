const espera = (ms) => new Promise((bien) => setTimeout(bien, ms));
const fotograma = () => new Promise((bien) => requestAnimationFrame(() => requestAnimationFrame(bien)));

// La rueda de la prueba se mueve sobre (40, 40): lo que no es cosa suya va más abajo.
document.body.style.margin = "0";
const arriba = document.body.appendChild(document.createElement("div"));
arriba.style.cssText = "height: 150px; overflow: hidden";
const zona = document.body.appendChild(document.createElement("div"));

/** Una caja de 300x100 con hijos de 200x100 en fila, y los estilos que se digan. */
function caja(estilo, hijo = "scroll-snap-align: start", cuantos = 6) {
  zona.innerHTML = `<style>
    #caja { display: flex; width: 300px; height: 100px; overflow: scroll; scroll-snap-type: x mandatory; scrollbar-width: none }
    #caja > div { flex: none; width: 200px; height: 100px }
    #caja { ${estilo} } #caja > div { ${hijo} }</style><div id=caja>${"<div></div>".repeat(cuantos)}</div>`;
  return zona.querySelector("#caja");
}

const casos = {
  async "las propiedades se entienden"() {
    const e = caja("", "");
    e.style.cssText = "scroll-snap-type: both proximity; scroll-snap-align: start end; scroll-snap-stop: always;" +
      "scroll-padding: 1px 2px 3px 4px; scroll-margin-inline: 5px 6px";
    const s = getComputedStyle(e);
    igual([s.scrollSnapType, s.scrollSnapAlign, s.scrollSnapStop], ["both", "start end", "always"]);
    igual([s.scrollPadding, s.scrollMarginLeft, s.scrollMarginRight], ["1px 2px 3px 4px", "5px", "6px"]);
    igual(["scroll-snap-type: x mandatory", "scroll-margin-top: 1px", "scroll-snap-type: z"].map((p) => CSS.supports(p)), [true, true, false]);
  },
  async "al desplazar acaba en el mas cercano"() {
    const e = caja("");
    const paradas = [];
    for (const x of [90, 110, 260, 390, 5000]) { e.scrollTo(x, 0); paradas.push(e.scrollLeft); }
    igual(paradas, [0, 200, 200, 400, 900]);
    e.scrollLeft = 330;
    igual(e.scrollLeft, 400);
  },
  async "sin pedirlo no se toca nada"() {
    const e = caja("scroll-snap-type: none");
    e.scrollTo(90, 0);
    igual(e.scrollLeft, 90);
    const otra = caja("", "");
    otra.scrollTo(90, 0);
    igual(otra.scrollLeft, 90);
    const vertical = caja("scroll-snap-type: y mandatory");
    vertical.scrollTo(90, 0);
    igual(vertical.scrollLeft, 90);
  },
  async "centro, final, relleno y margen"() {
    const llega = (estilo, hijo, x) => { const e = caja(estilo, hijo); e.scrollTo(x, 0); return e.scrollLeft; };
    igual(llega("", "scroll-snap-align: center", 160), 150);
    igual(llega("", "scroll-snap-align: end", 160), 100);
    igual(llega("scroll-padding-left: 20px", "scroll-snap-align: start", 160), 180);
    igual(llega("scroll-padding: 0 10%", "scroll-snap-align: start", 160), 170);
    igual(llega("", "scroll-snap-align: start; scroll-margin-left: 15px", 160), 185);
  },
  async "proximity solo si esta cerca"() {
    const e = caja("width: 250px; scroll-snap-type: x proximity", "scroll-snap-align: start; width: 600px");
    e.scrollTo(560, 0);
    igual(e.scrollLeft, 600);
    e.scrollTo(750, 0);
    igual(e.scrollLeft, 750);
  },
  async "scroll-snap-stop no deja saltarse ninguno"() {
    const e = caja("", "scroll-snap-align: start; scroll-snap-stop: always");
    e.scrollBy(590, 0);
    igual(e.scrollLeft, 200);
    const libre = caja("");
    libre.scrollBy(590, 0);
    igual(libre.scrollLeft, 600);
    libre.scrollBy(-30, 0);
    igual(libre.scrollLeft, 400);
  },
  async "dentro de algo mas grande que la caja se mueve libre"() {
    const e = caja("", "scroll-snap-align: start; width: 1000px", 3);
    e.scrollTo(420, 0);
    igual(e.scrollLeft, 420);
    e.scrollTo(960, 0);
    igual(e.scrollLeft, 1000);
  },
  async "de derecha a izquierda"() {
    const e = caja("direction: rtl");
    e.scrollTo(-110, 0);
    igual(e.scrollLeft, -200);
  },
  async "cada caja encaja solo lo suyo"() {
    const e = caja("", "scroll-snap-align: none");
    e.children[1].innerHTML = "<div style='width:100px;height:100px;overflow:scroll;scrollbar-width:none'><div style='width:500px;height:10px;scroll-snap-align:start'></div></div>";
    e.children[3].innerHTML = "<div><p style='margin:0;scroll-snap-align:start'>dentro</p></div>";
    e.scrollTo(150, 0);
    igual(e.scrollLeft, 600);
  },
  async "sigue encajado al cambiar de medidas"() {
    const e = caja("");
    e.scrollTo(400, 0);
    e.children[0].style.width = "260px";
    await fotograma();
    igual(e.scrollLeft, 460);
    e.children[1].remove();
    await fotograma();
    igual(e.scrollLeft, 260);
  },
  async "encaja desde el principio y al consultarlo"() {
    const e = caja("", "scroll-snap-align: center");
    igual(e.scrollLeft, 0);
    e.style.scrollPaddingLeft = "120px";
    e.firstChild.style.marginLeft = "90px";
    igual(e.scrollLeft, 0);
    e.firstChild.style.scrollSnapAlign = "none";
    igual(e.scrollLeft, 180);
  },
  async "scrollend avisa una vez y al final"() {
    for (const suave of [true, false]) {
      const e = caja("scroll-snap-type: none");
      const finales = [];
      e.onscrollend = () => finales.push(e.scrollLeft);
      e.scrollTo({ left: 700, behavior: suave ? "smooth" : "instant" });
      for (let i = 0; i < 60 && !finales.length; i++) await espera(50);
      await espera(200);
      igual(finales, [700]);
    }
    let ventana = 0;
    document.onscrollend = () => ventana++;
    zona.innerHTML = "<div style='height:5000px'></div>";
    scrollTo(0, 500);
    for (let i = 0; i < 60 && !ventana; i++) await espera(50);
    document.onscrollend = null;
    scrollTo(0, 0);
    igual(ventana, 1);
  },
  async "el foco llega sin animacion y la cabecera pegada no estorba"() {
    const e = caja("", "scroll-snap-align: none");
    e.lastChild.tabIndex = 0;
    e.style.scrollSnapType = "none";
    e.lastChild.focus();
    igual(e.scrollLeft > 800, true);
    zona.innerHTML = "<div id=c style='height:200px;overflow:auto;scroll-padding-top:100px'><div style='position:sticky;top:0'><input></div><div style='height:3000px'></div></div>";
    const c = document.getElementById("c");
    c.scrollTo(0, 900);
    c.querySelector("input").scrollIntoView();
    igual(c.scrollTop, 900);
  },
  async "los dos ejes a la vez"() {
    const e = caja("display: block; position: relative; scroll-snap-type: none", "position: absolute; width: 100px; height: 60px; scroll-snap-align: start", 3);
    const sitio = (n, x, y) => Object.assign(e.children[n].style, { left: `${x}px`, top: `${y}px` });
    sitio(0, 400, 300);
    sitio(1, 800, 700);
    Object.assign(e.children[2].style, { width: "3000px", height: "3000px", scrollSnapAlign: "none" });
    igual([e.scrollLeft, e.scrollTop], [0, 0]);
    e.style.scrollSnapType = "both mandatory";
    igual([e.scrollLeft, e.scrollTop], [400, 300]);
    e.scrollTo(700, 650);
    igual([e.scrollLeft, e.scrollTop], [800, 700]);
    sitio(1, 900, 750);
    igual([e.scrollLeft, e.scrollTop], [900, 750]);
  },
  async "dentro de algo escalado"() {
    caja("");
    zona.style.cssText = "transform: scale(2); transform-origin: 0 0";
    const e = document.getElementById("caja");
    e.scrollTo(330, 0);
    zona.style.cssText = "";
    igual(e.scrollLeft, 400);
  },
  async "volver atras para en el borde de algo grande"() {
    const e = caja("", "scroll-snap-align: start; width: 1000px", 3);
    e.scrollTo(1000, 0);
    e.scrollBy(-10, 0);
    igual(e.scrollLeft, 700);
  },
  async "con desplazamiento suave"() {
    const e = caja("");
    e.scrollTo({ left: 330, behavior: "smooth" });
    for (let i = 0; i < 40 && e.scrollLeft !== 400; i++) await espera(50);
    igual(e.scrollLeft, 400);
  },
  async "scrollIntoView deja el sitio que se pide"() {
    const e = caja("scroll-snap-type: none; scroll-padding-left: 30px", "scroll-margin-left: 5px");
    e.children[2].scrollIntoView({ inline: "start", block: "nearest" });
    igual(e.scrollLeft, 365);
    igual(scrollY, 0);
  },
  async "un enlace no queda debajo de la cabecera"() {
    zona.innerHTML = "<div style='height:3000px'></div><p id=destino style='margin:0'>aquí</p><div style='height:3000px'></div>";
    document.documentElement.style.scrollPaddingTop = "70px";
    location.hash = "destino";
    await fotograma();
    igual(Math.round(document.getElementById("destino").getBoundingClientRect().top), 70);
    document.documentElement.style.scrollPaddingTop = "";
    scrollTo(0, 0);
  },
  async "la ventana entera"() {
    zona.innerHTML = "<div style='height:2000px'></div><p id=p style='margin:0;scroll-snap-align:start'>aquí</p><div style='height:3000px'></div>";
    document.documentElement.style.scrollSnapType = "y mandatory";
    scrollTo(0, 1700);
    igual(scrollY, 2150);
    document.documentElement.style.scrollSnapType = "";
    scrollTo(0, 0);
    zona.innerHTML = "";
  },
  async "la rueda del raton acaba encajada"() {
    arriba.innerHTML = `<div style="width:300px;height:100px;overflow-y:scroll;scroll-snap-type:y mandatory">
      ${"<div style='height:100px;scroll-snap-align:start'></div>".repeat(40)}</div>`;
    const e = arriba.firstChild;
    const paradas = new Set();
    let movida = 0;
    let finales = 0;
    e.onscroll = () => { movida = performance.now(); };
    e.onscrollend = () => finales++;
    for (let i = 0; i < 300 && paradas.size < 3; i++) {
      await espera(20);
      if (movida && performance.now() - movida > 350) { paradas.add(e.scrollTop); movida = 0; }
    }
    arriba.innerHTML = "";
    if (paradas.size < 3) throw new Error(`se queda en ${[...paradas]}`);
    igual([...paradas].filter((y) => y % 100), []);
    igual(finales, 3);
  },
};
