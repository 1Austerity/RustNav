const espera = (ms) => new Promise((bien) => setTimeout(bien, ms));
const pedida = (n) => performance.getEntriesByType("resource").some((r) => r.name.endsWith(`/img/${n}`));

function limpia(html) {
  let zona = document.getElementById("zona");
  if (!zona) document.body.append((zona = Object.assign(document.createElement("div"), { id: "zona" })));
  zona.innerHTML = html;
  scrollTo(0, 0);
  return zona.querySelector("img");
}

async function carga(img) {
  for (let i = 0; i < 60 && !(img.complete && img.naturalWidth); i++) await espera(50);
  if (!img.naturalWidth) throw new Error(`no carga ${img.currentSrc}`);
}

async function quieta(img, n) {
  await espera(500);
  if (img.complete || pedida(n)) throw new Error("se ha descargado antes de tiempo");
}

const direccion = (marco) => marco.contentWindow.location.pathname;

async function abre(marco, n = "/marco") {
  for (let i = 0; i < 60 && !(direccion(marco) === n && marco.contentDocument.readyState === "complete"); i++) await espera(50);
  igual(direccion(marco), n);
}

const LEJOS = "<div style='height:6000px'></div>";

const casos = {
  async "loading se refleja"() {
    const img = new Image();
    igual(img.loading, "eager");
    img.loading = "LAZY";
    igual([img.loading, img.getAttribute("loading")], ["lazy", "LAZY"]);
    img.loading = "otra";
    igual(img.loading, "eager");
  },
  async "a la vista carga, con medidas y sin ellas"() {
    const img = limpia("<img loading=lazy src=/img/cerca1 width=50 height=50><img loading=lazy src=/img/cerca2>");
    await carga(img);
    await carga(img.nextSibling);
  },
  async "lejos espera al desplazamiento"() {
    const img = limpia(`${LEJOS}<img loading=lazy src=/img/lejos1>`);
    await quieta(img, "lejos1");
    img.scrollIntoView();
    await carga(img);
  },
  async "lejos no retrasa el load de la pagina"() {
    limpia("<iframe src=/marco width=300 height=200></iframe>");
    const marco = document.querySelector("iframe");
    await new Promise((bien, mal) => { marco.onload = bien; setTimeout(() => mal(new Error("sin load")), 5000); });
    const img = marco.contentDocument.querySelector("img");
    await espera(300);
    igual(img.complete, false);
    marco.contentWindow.scrollTo(0, 9000);
    await carga(img);
  },
  async "marco de otro sitio"() {
    const avisos = [];
    const anota = (e) => avisos.push(e.data);
    const llega = async (aviso) => {
      for (let i = 0; i < 200 && !avisos.includes(aviso); i++) await espera(50);
      if (!avisos.includes(aviso)) throw new Error(`falta ${aviso}; hay ${avisos}`);
    };
    addEventListener("message", anota);
    limpia(`<iframe src="http://localhost:${location.port}/ajeno" width=300 height=200></iframe>`);
    await llega("imagen 1");
    await llega("observador");
    await espera(300);
    igual(avisos.includes("imagen 2"), false);
    document.querySelector("iframe").contentWindow.postMessage("baja", "*");
    await llega("imagen 2");
    removeEventListener("message", anota);
  },
  async "pasar a eager o quitar el atributo la descarga"() {
    const img = limpia(`${LEJOS}<img loading=lazy src=/img/eager1><img loading=lazy src=/img/eager2>`);
    await quieta(img, "eager1");
    img.nextSibling.removeAttribute("loading");
    img.loading = "eager";
    await carga(img);
    await carga(img.nextSibling);
  },
  async "suelta espera a entrar en el documento"() {
    limpia("");
    const img = new Image();
    img.loading = "lazy";
    img.src = "/img/suelta";
    await quieta(img, "suelta");
    document.getElementById("zona").append(img);
    await carga(img);
  },
  async "sacar y volver a meter"() {
    const img = limpia(`${LEJOS}<img loading=lazy src=/img/fuera>`);
    await quieta(img, "fuera");
    img.remove();
    await espera(100);
    document.getElementById("zona").prepend(img);
    await carga(img);
  },
  async "cambiar src mientras espera"() {
    const img = limpia(`${LEJOS}<img loading=lazy src=/img/vieja>`);
    await quieta(img, "vieja");
    img.src = "/img/nueva";
    await quieta(img, "nueva");
    img.scrollIntoView();
    await carga(img);
    igual([img.currentSrc.endsWith("/img/nueva"), pedida("vieja")], [true, false]);
  },
  async "cambiar src cuando ya se ve"() {
    const img = limpia("<img loading=lazy src=/img/a1>");
    await carga(img);
    for (const n of ["a2", "a3", "a2"]) {
      const lista = new Promise((bien, mal) => { img.onload = bien; setTimeout(() => mal(new Error(`sin load ${n}`)), 3000); });
      img.src = `/img/${n}`;
      await lista;
      igual(img.currentSrc.endsWith(`/img/${n}`), true);
    }
  },
  async "quitar src deja de esperar"() {
    const img = limpia(`${LEJOS}<img loading=lazy src=/img/nada>`);
    await quieta(img, "nada");
    img.removeAttribute("src");
    img.scrollIntoView();
    await espera(400);
    igual(pedida("nada"), false);
  },
  async "srcset y picture"() {
    const img = limpia(`${LEJOS}<picture><source srcset=/img/fuente><img loading=lazy src=/img/otra></picture><img loading=lazy srcset="/img/doble 1x, /img/doble 2x">`);
    await quieta(img, "fuente");
    img.scrollIntoView();
    await carga(img);
    await carga(document.querySelector("#zona > img"));
    igual(pedida("otra"), false);
  },
  async "dentro de una lista con desplazamiento"() {
    const img = limpia(`<div id=lista style="height:200px;overflow:auto">${LEJOS}<img loading=lazy src=/img/lista></div>`);
    await quieta(img, "lista");
    document.getElementById("lista").scrollTop = 9000;
    await carga(img);
  },
  async "carrusel: la siguiente ya esta lista"() {
    const img = limpia("<div style='width:300px;overflow:hidden;white-space:nowrap'><div style='display:inline-block;width:300px'></div><img loading=lazy src=/img/carrusel></div>");
    await carga(img);
  },
  async "oculta espera a mostrarse"() {
    const img = limpia("<div hidden><img loading=lazy src=/img/oculta></div>");
    await quieta(img, "oculta");
    img.parentNode.hidden = false;
    await carga(img);
  },
  async "transparente tambien carga"() {
    const img = limpia("<img loading=lazy src=/img/transparente style='opacity:0;position:absolute;width:100%'>");
    await carga(img);
  },
  async "marco: a la vista se abre"() {
    limpia("<iframe loading=lazy src=/marco></iframe>");
    const marco = document.querySelector("iframe");
    let avisos = 0;
    marco.onload = () => avisos++;
    await abre(marco);
    await espera(100);
    igual(avisos, 1);
  },
  async "marco: lejos espera, y al cambiar src abre el ultimo"() {
    limpia(`${LEJOS}<iframe loading=LAZY src=/marco></iframe>`);
    const marco = document.querySelector("iframe");
    await espera(500);
    igual(direccion(marco), "blank");
    marco.src = "/marco-lejos";
    await espera(300);
    igual(direccion(marco), "blank");
    marco.scrollIntoView();
    await abre(marco, "/marco-lejos");
  },
  async "marco: lejos no retrasa el load"() {
    limpia("<iframe src=/marco-lejos width=300 height=200></iframe>");
    const marco = document.querySelector("iframe");
    await new Promise((bien, mal) => { marco.onload = bien; setTimeout(() => mal(new Error("sin load")), 5000); });
    const dentro = marco.contentDocument.querySelector("iframe");
    igual(direccion(dentro), "blank");
    marco.contentWindow.scrollTo(0, 9000);
    await abre(dentro);
  },
  async "marco: pasar a eager, y sacar y volver a meter"() {
    limpia(`${LEJOS}<iframe loading=lazy src=/marco></iframe><iframe loading=lazy src=/marco></iframe>`);
    const [uno, dos] = document.querySelectorAll("iframe");
    await espera(300);
    igual([direccion(uno), direccion(dos)], ["blank", "blank"]);
    uno.loading = "eager";
    await abre(uno);
    dos.remove();
    await espera(100);
    document.getElementById("zona").prepend(dos);
    await abre(dos);
  },
  async "marco: de otro sitio tambien se abre"() {
    limpia(`<iframe loading=lazy src="http://localhost:${location.port}/ajeno"></iframe>`);
    const marco = document.querySelector("iframe");
    await new Promise((bien, mal) => { marco.onload = bien; setTimeout(() => mal(new Error("sin load")), 5000); });
  },
  async "marco: navegarlo antes anula la espera"() {
    limpia(`${LEJOS}<iframe loading=lazy src=/marco></iframe>`);
    const marco = document.querySelector("iframe");
    await espera(200);
    marco.contentWindow.location.replace("/marco-lejos");
    await abre(marco, "/marco-lejos");
    marco.scrollIntoView();
    await espera(500);
    igual(direccion(marco), "/marco-lejos");
  },
  async "decode termina al cargar"() {
    const img = limpia("<img loading=lazy src=/img/decode>");
    await img.decode();
    igual(img.naturalWidth, 30);
  },
};
