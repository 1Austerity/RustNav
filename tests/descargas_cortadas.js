// Casos de descargas_cortadas.rs. El servidor corta la primera petición de cada ruta «/corta/».
function cargar(etiqueta, propiedades) {
  return new Promise(listo => {
    const elemento = Object.assign(document.createElement(etiqueta), propiedades);
    elemento.onload = () => listo({ suceso: "load", elemento });
    elemento.onerror = () => listo({ suceso: "error", elemento });
    document.body.append(elemento);
  });
}

async function leer(url) { return (await (await fetch(url)).text()).length; }

async function dosVeces(url) {
  await rechaza(() => leer(url));
  igual(await leer(url), 400);
  igual(await leer(url), 400);
}

async function pedirXhr(url, sincrona) {
  const x = new XMLHttpRequest();
  x.open("GET", url, !sincrona);
  if (sincrona) {
    try { x.send(); } catch (e) { return e.name; }
    return x.responseText.length;
  }
  return new Promise(listo => {
    x.onload = () => listo(x.responseText.length);
    x.onerror = () => listo(`error ${x.status} ${x.responseText.length}`);
    x.send();
  });
}

const casos = {
  async "fetch con longitud"() { await dosVeces("/corta/a.txt"); },
  async "fetch por trozos"() { await dosVeces("/corta/b.txt?trozos"); },
  async "los datos llegan antes que el error"() {
    const respuesta = await fetch("/corta-siempre/c.txt");
    igual(respuesta.status, 200);
    const lector = respuesta.body.getReader();
    let leidos = 0;
    await rechaza(async () => {
      for (;;) {
        const { done, value } = await lector.read();
        if (done) return;
        leidos += value.length;
      }
    });
    igual(leidos, 400);
    await rechaza(() => lector.closed);
  },
  async "dos peticiones a la vez"() {
    const url = "/corta/d.txt";
    const primera = leer(url).catch(e => e.name);
    await new Promise(listo => setTimeout(listo, 100));
    igual([await primera, await leer(url)], ["TypeError", 400]);
  },
  async "una petición que espera a la cortada"() {
    const url = "/corta/e.txt";
    const pedidas = [fetch(url), fetch(url), fetch(url)].map(p => p.then(r => r.text()).then(t => t.length, e => e.name));
    const hay = await Promise.all(pedidas);
    igual(hay.includes("TypeError") && hay.includes(400) && hay.every(r => r === 400 || r === "TypeError"), true);
  },
  async "XMLHttpRequest"() {
    igual(await pedirXhr("/corta/f.txt"), "error 0 0");
    igual(await pedirXhr("/corta/f.txt"), 400);
    igual(await pedirXhr("/corta/g.txt", true), "NetworkError");
    igual(await pedirXhr("/corta/g.txt", true), 400);
  },
  async "script"() {
    igual((await cargar("script", { src: "/corta/h.js" })).suceso, "error");
    igual(window.veces, undefined);
    igual((await cargar("script", { src: "/corta/h.js" })).suceso, "load");
    igual(window.veces, 1);
  },
  async "módulo"() {
    await rechaza(() => import("/corta/i.mjs"));
    igual((await import("/corta/j.mjs?sin-longitud")).valor, 7);
  },
  async "hoja de estilo"() {
    document.body.insertAdjacentHTML("beforeend", "<div id=marca></div>");
    const ancho = () => getComputedStyle(document.getElementById("marca")).width;
    const primera = await cargar("link", { rel: "stylesheet", href: "/corta/k.css" });
    igual(primera.suceso, "error");
    igual(ancho() === "77px", false);
    igual((await cargar("link", { rel: "stylesheet", href: "/corta/k.css" })).suceso, "load");
    igual(ancho(), "77px");
  },
  async "imagen"() {
    igual((await cargar("img", { src: "/corta/l.svg" })).suceso, "error");
    const segunda = await cargar("img", { src: "/corta/m.svg?sin-longitud" });
    igual([segunda.suceso, segunda.elemento.naturalWidth], ["load", 20]);
  },
  async "una página cortada enseña lo que ha llegado"() {
    const { suceso, elemento } = await cargar("iframe", { src: "/corta/n.html" });
    igual([suceso, elemento.contentDocument.body.textContent], ["load", "unodos"]);
    igual(elemento.contentWindow.performance.getEntriesByType("navigation").length, 1);
  },
  async "EventSource vuelve a conectarse"() {
    const fuente = new EventSource("/corta-siempre/o.eventos");
    const datos = [];
    await new Promise(listo => {
      fuente.onmessage = e => { if (datos.push(e.data) === 2) listo(); };
    });
    fuente.close();
    igual(datos, ["1", "2"]);
  },
  async "sin longitud, cerrar la conexión es terminar"() {
    igual(await leer("/corta/p.txt?sin-longitud"), 400);
    igual(await pedirXhr("/corta/p.txt?sin-longitud"), 400);
  },
};
