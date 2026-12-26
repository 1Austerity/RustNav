// Casos de pantalla.rs.
const espera = (ms) => new Promise((bien) => setTimeout(bien, ms));
const encendida = async () => (await (await fetch("/pantalla")).text()) === "true";

async function queda(debe) {
  for (let i = 0; i < 40 && (await encendida()) !== debe; i++) await espera(100);
  igual(await encendida(), debe);
}

async function sigueApagada() {
  for (let i = 0; i < 12; i++) {
    igual(await encendida(), false);
    await espera(100);
  }
}

let clip;
async function reproduce(etiqueta, atributos) {
  clip ??= URL.createObjectURL(new Blob(
    [Uint8Array.from((await (await fetch("/clip")).text()).match(/../g), (x) => parseInt(x, 16))], { type: "video/mp4" }));
  const medio = Object.assign(document.createElement(etiqueta), { src: clip, ...atributos });
  medio.style.cssText = "display:block;width:80vw;height:80vh";
  document.body.append(medio);
  await medio.play();
  return medio;
}

async function quita(medio) {
  medio.remove();
  await queda(false);
}

const casos = {
  async "video con sonido, y pausa"() {
    const video = await reproduce("video", { loop: true });
    await queda(true);
    await espera(2500);
    igual(await encendida(), true);
    video.pause();
    await queda(false);
    await video.play();
    await queda(true);
    await quita(video);
  },
  async "al terminar se suelta"() {
    const video = await reproduce("video", {});
    await queda(true);
    await new Promise((bien) => { video.onended = bien; });
    await quita(video);
  },
  async "mudo y grande cuenta"() {
    const video = await reproduce("video", { muted: true });
    await queda(true);
    await quita(video);
  },
  async "la decoracion y la musica no cuentan"() {
    const fondo = await reproduce("video", { muted: true, loop: true });
    // Windows no abre una canción si el equipo no tiene por dónde sonar.
    const musica = (await (await fetch("/suena")).text()) === "true" && await reproduce("audio", { loop: true });
    const anuncio = await reproduce("video", { muted: true });
    anuncio.style.cssText = "width:60px;height:40px";
    await espera(400);
    await sigueApagada();
    for (const medio of [fondo, musica, anuncio]) if (medio) medio.remove();
  },
  async "wakeLock: pedir y soltar"() {
    const uno = await navigator.wakeLock.request();
    const dos = await navigator.wakeLock.request("screen");
    igual([uno.released, uno.type], [false, "screen"]);
    await queda(true);
    let avisos = 0;
    uno.onrelease = (e) => { avisos += e.isTrusted && e.target === uno ? 1 : 100; };
    igual(await uno.release(), undefined);
    await uno.release();
    igual([uno.released, dos.released, avisos], [true, false, 1]);
    await espera(300);
    igual(await encendida(), true);
    await dos.release();
    await queda(false);
  },
  async "wakeLock: un marco que se quita lo suelta"() {
    const marco = Object.assign(document.createElement("iframe"), { src: "/marco" });
    await new Promise((bien) => { marco.onload = bien; document.body.append(marco); });
    await marco.contentWindow.navigator.wakeLock.request();
    await queda(true);
    marco.remove();
    await queda(false);
  },
  async "otra pestana delante: oculta, sin avisos de mas, y a la vuelta visible"() {
    igual(document.visibilityState, "visible");
    const estados = [];
    document.addEventListener("visibilitychange", () => estados.push(document.visibilityState));
    const cierre = await navigator.wakeLock.request();
    const video = await reproduce("video", { loop: true });
    await queda(true);
    addEventListener("click", () => open("/otra"), { once: true });
    for (let i = 0; i < 80 && !estados.length; i++) await espera(50);
    igual([estados, document.hidden, cierre.released], [["hidden"], true, true]);
    await queda(false);
    let error = null;
    try { await navigator.wakeLock.request(); } catch (e) { error = e; }
    igual(error && error.name, "NotAllowedError");
    for (let i = 0; i < 160 && estados.length < 2; i++) await espera(50);
    igual([estados, document.hidden], [["hidden", "visible"], false]);
    await queda(true);
    await quita(video);
  },
};
