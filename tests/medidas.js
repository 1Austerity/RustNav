const zona = document.body.appendChild(document.createElement("div"));
zona.style.cssText = "position:absolute;left:0;top:0;width:400px;font:20px/1.5 Consolas";
const $ = (selector) => zona.querySelector(selector);
/** Pone `html` y devuelve ancho y alto de `#x`. */
const mide = (html, selector = "#x") => {
  zona.innerHTML = html;
  const { width, height } = $(selector).getBoundingClientRect();
  return [width, height].map(Math.round);
};
const SVG = `<svg id=x viewBox="0 0 2 1"></svg>`;
const DIBUJO = `data:image/svg+xml,${encodeURIComponent('<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 200 100"/>')}`;

const casos = {
  "aspect-ratio decide la medida que falta"() {
    igual(mide(`<div id=x style="position:absolute;height:100px;aspect-ratio:2"></div>`), [200, 100]);
    igual(mide(`<div id=x style="float:left;aspect-ratio:2;min-height:50px"></div>`), [100, 50]);
    igual(mide(`<div style="display:flex"><div id=x style="height:60px;aspect-ratio:1"></div></div>`), [60, 60]);
    igual(mide(`<div style="width:100px;aspect-ratio:2"><div id=x style="height:100%"></div></div>`), [100, 50]);
  },
  "con aspect-ratio nunca corta lo que hay dentro"() {
    const alto = `<div style="height:150px"></div>`;
    igual(mide(`<div id=x style="width:100px;aspect-ratio:1">${alto}</div>`), [100, 150]);
    igual(mide(`<div id=x style="width:100px;aspect-ratio:1;min-height:0">${alto}</div>`), [100, 100]);
    igual(mide(`<div id=x style="width:100px;aspect-ratio:1;overflow:hidden">${alto}</div>`), [100, 100]);
    igual(mide(`<div style="display:flex;flex-direction:column"><div id=x style="width:100px;aspect-ratio:1">${alto}</div></div>`), [100, 150]);
  },
  "un svg sin medidas ocupa el ancho y guarda la proporcion"() {
    for (const caja of ["block", "flex;flex-direction:column", "grid"])
      igual(mide(`<div style="width:200px;display:${caja}">${SVG}</div>`), [200, 100]);
    igual(mide(`<div style="width:200px"><svg id=x viewBox="0 0 2 1" height="30"></svg></div>`), [60, 30]);
  },
  async "una imagen vectorial sin medidas"() {
    zona.innerHTML = `<div style="width:120px"><img id=x style="width:100%"></div><img id=y style="height:40px">`;
    for (const imagen of zona.querySelectorAll("img")) { imagen.src = DIBUJO; await imagen.decode(); }
    igual(["#x", "#y"].map((s) => [$(s).clientWidth, $(s).clientHeight]), [[120, 60], [80, 40]]);
  },
  "sticky se pega y no se sale de su caja"() {
    zona.innerHTML = `<div id=c style="height:100px;overflow:auto;padding:10px 0">
      <div style="height:200px"><div id=x style="position:sticky;top:5px;height:20px"></div></div><div style="height:400px"></div></div>`;
    const caja = $("#c"), arriba = () => $("#x").getBoundingClientRect().top - caja.getBoundingClientRect().top;
    igual([0, 60, 195, 260].map((y) => { caja.scrollTop = y; return arriba(); }), [15, 15, -5, -70]);
  },
  "sibling-index cuenta y se vuelve a contar"() {
    zona.innerHTML = `<style>#c > div { width: calc(sibling-index() * 10px + sibling-count() * 100px) }</style><div id=c><div></div><div></div><div></div></div>`;
    const anchos = () => [...$("#c").children].map((e) => e.offsetWidth);
    igual(anchos(), [310, 320, 330]);
    $("#c").firstChild.remove();
    igual(anchos(), [210, 220]);
  },
  "los rectangulos de un trozo de texto"() {
    zona.innerHTML = `<div id=x style="width:fit-content">abcdefghij</div><div id=y style="width:0">uno dos</div><div id=z dir=rtl style="width:fit-content">אבגד</div>`;
    const trozo = (selector, desde, hasta) => {
      const rango = document.createRange(), texto = $(selector).firstChild;
      rango.setStart(texto, desde);
      rango.setEnd(texto, hasta);
      return [...rango.getClientRects()].map((r) => ({ x: r.x, ancho: r.width, y: r.y }));
    };
    const entero = $("#x").getBoundingClientRect().width, letra = entero / 10;
    const [medio] = trozo("#x", 3, 5);
    igual([medio.x, medio.ancho].map((v) => Math.round(v * 4)), [3 * letra, 2 * letra].map((v) => Math.round(v * 4)));
    const lineas = trozo("#y", 0, 7).filter((r) => r.ancho > 0);
    igual([lineas.length, lineas[1].y - lineas[0].y], [2, 30]);
    // De derecha a izquierda, la primera letra es la de más a la derecha.
    const [primera] = trozo("#z", 0, 1), caja = $("#z").getBoundingClientRect();
    igual(Math.round(primera.x + primera.ancho), Math.round(caja.right));
  },
  "que letra hay en un punto"() {
    zona.innerHTML = `<div id=x style="width:fit-content">abcdefghij</div>`;
    const caja = $("#x").getBoundingClientRect(), letra = caja.width / 10;
    const lugares = [0.2, 3.2, 3.8, 9.9].map((n) => {
      const lugar = document.caretPositionFromPoint(n * letra, caja.top + 15);
      return [lugar.offsetNode === $("#x").firstChild, lugar.offset];
    });
    igual(lugares, [[true, 0], [true, 3], [true, 4], [true, 10]]);
  },
  "las celdas dan altura a lo que llevan dentro"() {
    const tabla = (celda) => `<table style="border-spacing:0"><tr><td style="padding:0;height:100px;${celda}`;
    igual(mide(`${tabla('')}"><div id=x style="width:30px;height:100%"></div></td></tr></table>`), [30, 100]);
    igual(mide(`${tabla('')}"><div id=x style="width:30px;height:50%"></div></td></tr></table>`), [30, 50]);
    zona.innerHTML = `${tabla('vertical-align:middle')}"><div id=x style="position:absolute;width:10px;height:10px"></div><div style="height:20px"></div></td></tr></table>`;
    igual($("#x").getBoundingClientRect().top, 40);
  },
  "subindices y superindices"() {
    zona.innerHTML = `<div style="font:100px/1 Consolas"><span id=x>a</span><span id=b style="vertical-align:sub">a</span><span id=p style="vertical-align:super">a</span></div>`;
    const [normal, baja, sube] = ["#x", "#b", "#p"].map((s) => $(s).getBoundingClientRect().top);
    igual([baja - normal, normal - sube].map((v) => Math.round(v / 5) * 5), [20, 35]);
  },
  "una imagen estirada en una rejilla"() {
    zona.innerHTML = `<div style="display:grid;grid-auto-columns:max-content;height:80px"><canvas id=x width=20 height=10 style="height:100%"></canvas></div>`;
    igual([$("#x").offsetWidth, $("#x").offsetHeight], [160, 80]);
  },
};
