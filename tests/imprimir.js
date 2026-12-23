// Las hojas son un A4 a 144 puntos por pulgada: 718 × 1047 píxeles CSS que miden 1077 × 1571.
const ESCALA = 1.5;
const ROJO = "#ff0000", VERDE = "#00ff00", AZUL = "#0000ff", BLANCO = "#ffffff";

const escena = document.createElement("div");
const estilo = document.createElement("style");
document.head.append(estilo);

const poner = (html, css = "") => {
  estilo.textContent = `
    * { margin: 0; padding: 0 }
    html { print-color-adjust: exact }
    .rojo { background: ${ROJO} } .verde { background: ${VERDE} } .azul { background: ${AZUL} }
    ${css}`;
  document.body.append(escena);
  // Lo demás que haya en la página es de la prueba.
  for (const otro of document.body.children) {
    if (otro !== escena && otro.localName !== "script") otro.style.display = "none";
  }
  escena.innerHTML = html;
};
const evento = (objeto, nombre) =>
  new Promise((listo) => objeto.addEventListener(nombre, listo, { once: true }));
// Los colores de arriba abajo en una columna de cada hoja, con la altura en píxeles CSS.
const hojas = async (x = 3) => {
  const datos = await (await fetch(`/hojas?x=${Math.round(x * ESCALA)}&${Math.random()}`)).json();
  return datos.map((tramos) =>
    // Los bordes entre colores pueden caer en mitad de un punto.
    tramos.map(([color, alto]) => [color, Math.round(alto / ESCALA)]).filter(([, alto]) => alto > 1),
  );
};
const imprimir = async (x) => {
  const fin = evento(window, "afterprint");
  print();
  await fin;
  return hojas(x);
};
const colores = (hoja) => hoja.map(([color]) => color);
const cerca = (a, b, que, margen = 2) => {
  if (Math.abs(a - b) > margen) throw new Error(`${que}: ${a}, y no ${b}`);
};
const bloque = (color, alto, mas = "") => `<div class="${color}" style="height:${alto}px;${mas}"></div>`;

const casos = {
  async "una página corta ocupa una hoja, desde arriba"() {
    poner(bloque("rojo", 100) + bloque("verde", 50));
    const [hoja, ...otras] = await imprimir();
    igual(otras.length, 0);
    igual(colores(hoja), [ROJO, VERDE, BLANCO]);
    cerca(hoja[0][1], 100, "rojo");
    cerca(hoja[1][1], 50, "verde");
  },
  async "lo que no se debe partir pasa entero a la hoja siguiente"() {
    const bloques = [..."rvarvarvar"].map((letra) =>
      bloque({ r: "rojo", v: "verde", a: "azul" }[letra], 300, "break-inside: avoid"),
    );
    poner(bloques.join(""));
    const partes = await imprimir();
    // Tres caben en 1047 píxeles; el cuarto empezaría cortado.
    igual(partes.map(colores), [[ROJO, VERDE, AZUL], [ROJO, VERDE, AZUL], [ROJO, VERDE, AZUL], [ROJO, BLANCO]]);
    for (const [, alto] of partes.flat().filter(([color]) => color !== BLANCO)) cerca(alto, 300, "bloque");
  },
  async "lo que no cabe en una hoja se parte"() {
    poner(bloque("rojo", 1500, "break-inside: avoid") + bloque("verde", 100));
    const partes = await imprimir();
    igual(partes.map(colores), [[ROJO], [ROJO, VERDE, BLANCO]]);
    cerca(partes[0][0][1], 1047, "primera hoja");
    cerca(partes[1][0][1], 453, "resto");
  },
  async "saltos de hoja, también con los nombres antiguos"() {
    poner(
      bloque("rojo", 100) +
        bloque("verde", 100, "break-before: page") +
        bloque("azul", 100, "page-break-after: always") +
        bloque("rojo", 100),
    );
    igual((await imprimir()).map(colores), [[ROJO], [VERDE, AZUL], [ROJO, BLANCO]]);
    igual(CSS.supports("page-break-before", "always"), true);
  },
  async "un título no se queda solo al final de la hoja"() {
    poner(
      bloque("rojo", 960) +
        bloque("verde", 60, "break-after: avoid") +
        bloque("azul", 90, "break-inside: avoid"),
    );
    igual((await imprimir()).map(colores), [[ROJO], [VERDE, AZUL, BLANCO]]);
  },
  async "las líneas de texto no se cortan"() {
    // Cada línea ocupa 100 píxeles y su letra, un cuadrado, los del medio.
    poner(
      `<p>${"█<br>".repeat(12)}</p>`,
      `p { font: 40px/100px monospace; color: ${ROJO}; -webkit-text-fill-color: ${ROJO} }`,
    );
    const partes = await imprimir(10);
    const letras = partes.map((hoja) => hoja.filter(([color]) => color === ROJO));
    igual(letras.map((l) => l.length), [10, 2]);
    const alto = letras[0][0][1];
    for (const [, otro] of letras.flat()) cerca(otro, alto, "letra", 1);
  },
  async "los estilos para el papel y los de la pantalla"() {
    poner(
      `<nav class="rojo">menú</nav><main>${bloque("verde", 50)}</main>`,
      `nav { height: 50px; font-size: 0 }
       @media print { nav { display: none } main { padding-top: 20px } }
       @media print and (min-width: 700px) and (max-width: 730px) { .verde { background: ${AZUL} } }`,
    );
    igual((await imprimir()).map(colores), [[BLANCO, AZUL, BLANCO]]);
    igual(getComputedStyle(escena.querySelector("nav")).display, "block");
    igual(getComputedStyle(escena.querySelector(".verde")).backgroundColor, "rgb(0, 255, 0)");
  },
  async "los fondos no se imprimen si no se piden"() {
    poner(
      `<section>${bloque("rojo", 100)}<p>█</p></section>`,
      `html { print-color-adjust: economy }
       body { background: ${AZUL} }
       p { font: 40px/100px monospace; color: #fff; margin-left: 0 }`,
    );
    const [hoja] = await imprimir(10);
    // Ni el fondo de la página ni el del bloque; el texto blanco se oscurece.
    igual(hoja[0][0], BLANCO);
    if (hoja[0][1] < 100) throw new Error("se ha impreso el fondo rojo");
    const letra = parseInt(hoja[1][0].slice(1, 3), 16);
    if (!(letra < 0xa0)) throw new Error(`el texto no se lee: ${hoja[1][0]}`);
  },
  async "una página más ancha que el papel se encoge"() {
    poner(
      `<div style="width: 1000px; display: flex">
         <div class="rojo" style="width: 900px; height: 100px"></div>
         <div class="azul" style="width: 100px; height: 100px"></div>
       </div>`,
    );
    const [hoja] = await imprimir(715);
    igual(colores(hoja), [AZUL, BLANCO]);
    cerca(hoja[0][1], 72, "alto");
  },
  async "lo fijo se repite en cada hoja y lo pegajoso no"() {
    poner(
      `<nav class="azul"></nav>${bloque("verde", 1500)}<header class="rojo"></header><footer class="rojo"></footer>`,
      `header, footer { position: fixed; left: 0; top: 0; width: 20px; height: 30px }
       footer { top: auto; bottom: 0 }
       nav { position: sticky; top: 0; height: 60px }`,
    );
    igual((await imprimir(3)).map(colores), [[ROJO, AZUL, VERDE, ROJO], [ROJO, VERDE, BLANCO, ROJO]]);
    // Sin lo fijo, se ve dónde sigue la segunda hoja.
    igual((await imprimir(40)).map(colores), [[AZUL, VERDE], [VERDE, BLANCO]]);
  },
  async "el fondo de la página llena la última hoja"() {
    poner(bloque("rojo", 1100), `body { background: ${AZUL} }`);
    igual((await imprimir()).map(colores), [[ROJO], [ROJO, AZUL]]);
  },
  async "las imágenes que esperaban a verse también salen"() {
    poner(`${bloque("verde", 5000)}<img loading="lazy" style="display: block" src="/roja.svg?${Math.random()}">`);
    const partes = await imprimir(3);
    igual(partes.length, 5);
    igual(colores(partes[4]), [VERDE, ROJO, BLANCO]);
    cerca(partes[4][1][1], 200, "imagen");
  },
  async "los dibujos que cambian con el papel no se quedan esperando"() {
    const dibujo = `<svg viewBox="0 0 10 10"><path d="M0 0h10v10H0z"/></svg>`;
    poner(
      `<i>${dibujo}</i>`.repeat(20),
      `svg { display: block; width: 20px; height: 20px; fill: currentColor }
       i { color: ${ROJO} }
       @media print { i { color: ${AZUL} } }`,
    );
    await new Promise((listo) => setTimeout(listo, 300));
    const inicio = performance.now();
    const [hoja] = await imprimir();
    igual(colores(hoja), [AZUL, BLANCO]);
    cerca(hoja[0][1], 400, "dibujos");
    if (performance.now() - inicio > 5000) throw new Error("ha agotado la espera");
  },
  async "la página solo nota los avisos de imprimir"() {
    poner(bloque("verde", 5000));
    scrollTo(0, 700);
    await new Promise((listo) => requestAnimationFrame(() => requestAnimationFrame(listo)));
    const antes = [innerWidth, innerHeight, devicePixelRatio, scrollY];
    const notado = [];
    const anotar = (e) => notado.push(e.type === "change" ? `print: ${e.matches}` : e.type);
    const medio = matchMedia("print");
    const quitar = new AbortController();
    for (const nombre of ["beforeprint", "afterprint", "resize", "scroll"]) {
      addEventListener(nombre, anotar, { signal: quitar.signal });
    }
    medio.addEventListener("change", anotar, { signal: quitar.signal });
    igual((await imprimir()).length, 5);
    await new Promise((listo) => setTimeout(listo, 300));
    quitar.abort();
    igual(notado, ["beforeprint", "print: true", "afterprint", "print: false"]);
    igual([innerWidth, innerHeight, devicePixelRatio, scrollY], antes);
    scrollTo(0, 0);
  },
  async "lo que cambia la página antes de imprimir se imprime"() {
    poner(bloque("rojo", 100));
    addEventListener("beforeprint", () => poner(bloque("azul", 40)), { once: true });
    igual((await imprimir()).map(colores), [[AZUL, BLANCO]]);
  },
  async "se puede volver a imprimir nada más terminar"() {
    poner(bloque("rojo", 100));
    print();
    await evento(window, "afterprint");
    // La impresora todavía está con lo anterior.
    poner(bloque("azul", 40));
    let partes = await imprimir();
    // Las hojas del primer trabajo pueden seguir ahí.
    if (colores(partes[0])[0] === ROJO) partes = await hojas();
    igual(partes.map(colores), [[AZUL, BLANCO]]);
  },
  async "un marco se imprime sin la página que lo contiene"() {
    poner(`${bloque("rojo", 300)}<iframe style="border: 0; width: 50px; height: 30px"></iframe>`);
    const marco = escena.querySelector("iframe");
    const carga = evento(marco, "load");
    // Llama a `print()` mientras se carga, y se imprime al terminar.
    marco.src = "/factura";
    await carga;
    const partes = await hojas(3);
    igual(partes.map(colores), [[AZUL, BLANCO]]);
    cerca(partes[0][0][1], 200, "factura");
    // Y la página sigue como estaba.
    igual((await imprimir()).map((hoja) => colores(hoja)[0]), [ROJO]);
  },
  async "las transiciones no dejan nada a medias"() {
    poner(
      bloque("rojo", 100),
      `.rojo { transition: all 5s } @media print { .rojo { background: ${AZUL}; } }`,
    );
    igual((await imprimir()).map(colores), [[AZUL, BLANCO]]);
  },
};
