const espera = (ms) => new Promise((bien) => setTimeout(bien, ms));
const como = (promesa) => promesa.then(() => "bien", (e) => e?.name ?? e);
const de = (elemento, propiedad, pseudo) => getComputedStyle(elemento, pseudo).getPropertyValue(propiedad);
/** Un elemento nuevo con ese estilo, ya calculado. */
const nuevo = (estilo = "", clase = "") => {
  const elemento = document.createElement("div");
  elemento.style.cssText = estilo;
  elemento.className = clase;
  document.body.append(elemento);
  de(elemento, "width");
  return elemento;
};
const cerca = (real, esperado, margen = 1) => {
  if (!(Math.abs(real - esperado) <= margen)) throw new Error(`${real}, y se esperaba ${esperado}`);
};
/** Los sucesos de animación que le llegan a un elemento. */
const apunta = (elemento) => {
  const lista = [];
  for (const clase of ["run", "start", "end", "cancel"]) elemento.addEventListener("transition" + clase, (e) => lista.push(clase));
  for (const clase of ["start", "iteration", "end", "cancel"]) elemento.addEventListener("animation" + clase, (e) => lista.push(e.animationName + " " + clase));
  return lista;
};
const hoja = document.createElement("style");
hoja.textContent = `
  @keyframes ancho { from { width: 0px } to { width: 100px } }
  @keyframes alto { from { height: 0px } to { height: 100px } }
  @keyframes pasos { 0% { width: 0px; animation-timing-function: linear } 25% { width: 40px; animation-timing-function: step-end } 100% { width: 80px } }
  .antes::before { content: "x"; display: block; animation: alto 100s linear }
`;
document.head.append(hoja);

const casos = {
  async "una transición tiene su objeto"() {
    const caja = nuevo("width: 0px; transition: width 100s linear 2s");
    igual(caja.getAnimations(), []);
    caja.style.width = "100px";
    const [una, ...mas] = caja.getAnimations();
    igual([mas.length, una.constructor.name, una instanceof Animation, una.transitionProperty, una.playState], [0, "CSSTransition", true, "width", "running"]);
    igual(caja.getAnimations()[0] === una, true);
    const { delay, duration, fill, iterations, easing } = una.effect.getTiming();
    igual([delay, duration, fill, iterations, easing], [2000, 100000, "backwards", 1, "linear"]);
    igual([una.effect.target === caja, una.effect.pseudoElement], [true, null]);
    igual(una.effect.getKeyframes().map((k) => [k.offset, k.easing, k.width]), [[0, "linear", "0px"], [1, "linear", "100px"]]);
    una.pause();
    una.currentTime = 52000;
    igual([una.playState, de(caja, "width")], ["paused", "50px"]);
    una.currentTime = 1000;
    igual(de(caja, "width"), "0px");
    igual(document.getAnimations().includes(una), true);
  },
  async "una animación tiene su objeto"() {
    const caja = nuevo("animation: ancho 10s linear 3 alternate both -2s");
    const [una] = caja.getAnimations();
    igual([una.constructor.name, una.animationName], ["CSSAnimation", "ancho"]);
    const { delay, duration, fill, iterations, direction } = una.effect.getTiming();
    igual([delay, duration, fill, iterations, direction], [-2000, 10000, "both", 3, "alternate"]);
    una.pause();
    for (const [tiempo, ancho] of [[0, 20], [8000, 100], [13000, 50], [23000, 50], [3000, 50], [27999, 100], [90000, 100]]) {
      una.currentTime = tiempo;
      cerca(parseFloat(de(caja, "width")), ancho, 0.1);
    }
    igual(una.effect.getComputedTiming().currentIteration, 2);
  },
  async "los fotogramas clave y sus ritmos"() {
    const caja = nuevo("animation: pasos 1s ease-in paused");
    igual(caja.getAnimations()[0].effect.getKeyframes().map((k) => [k.offset, k.easing, k.width]),
      [[0, "linear", "0px"], [0.25, "steps(1)", "40px"], [1, "ease-in", "80px"]]);
  },
  async "esperar a que acabe"() {
    const caja = nuevo("opacity: 1; transition: opacity 80ms");
    const sucesos = apunta(caja);
    caja.style.opacity = 0;
    const inicio = performance.now();
    const acabadas = await Promise.all(caja.getAnimations().map((una) => una.finished));
    cerca(performance.now() - inicio, 130, 100);
    igual([acabadas.length, acabadas[0].playState, de(caja, "opacity")], [1, "finished", "0"]);
    await espera(50);
    igual([sucesos, caja.getAnimations()], [["run", "start", "end"], []]);
    // Y las animaciones.
    const otra = nuevo("animation: ancho 60ms 2");
    const sus = apunta(otra);
    await otra.getAnimations()[0].finished;
    await espera(50);
    igual([sus, otra.getAnimations()], [["ancho start", "ancho iteration", "ancho end"], []]);
  },
  async "terminarla, pararla y cancelarla"() {
    const caja = nuevo("width: 0px; transition: width 100s");
    const sucesos = apunta(caja);
    caja.style.width = "100px";
    let [una] = caja.getAnimations();
    una.finish();
    igual([una.playState, de(caja, "width")], ["finished", "100px"]);
    await una.finished;
    await espera(60);
    igual(sucesos, ["run", "start", "end"]);

    sucesos.length = 0;
    caja.style.width = "0px";
    [una] = caja.getAnimations();
    await una.ready;
    const final = como(una.finished);
    una.cancel();
    igual([una.playState, una.currentTime, de(caja, "width"), caja.getAnimations()], ["idle", null, "0px", []]);
    igual(await final, "AbortError");
    await espera(60);
    igual([sucesos.filter((suceso) => suceso !== "start"), caja.getAnimations()], [["run", "cancel"], []]);
  },
  async "una animación cancelada no vuelve a empezar"() {
    const caja = nuevo("animation: ancho 100s linear -50s");
    const sucesos = apunta(caja);
    const [una] = caja.getAnimations();
    igual(Math.round(parseFloat(de(caja, "width"))), 50);
    una.cancel();
    caja.style.color = "red";
    igual([caja.getAnimations(), una.playState], [[], "idle"]);
    await espera(60);
    igual([caja.getAnimations(), sucesos.at(-1)], [[], "ancho cancel"]);
    una.play();
    cerca(parseFloat(de(caja, "width")), 50);
    igual(una.playState, "running");
  },
  async "si el estilo la quita, se cancela"() {
    const caja = nuevo("animation: ancho 100s");
    const [una] = caja.getAnimations();
    const promesas = [una.ready, una.finished].map(como);
    let avisos = 0;
    una.oncancel = () => avisos++;
    caja.style.animation = "";
    igual(una.playState, "idle");
    igual(await Promise.all(promesas), ["AbortError", "AbortError"]);
    await espera(30);
    igual(avisos, 1);
  },
  async "añadir otra animación la empieza y no repite la primera"() {
    const caja = nuevo("animation: ancho 50ms");
    const sucesos = apunta(caja);
    await caja.getAnimations()[0].finished;
    await espera(40);
    caja.style.animation = "ancho 50ms, alto 100s linear -50s";
    igual(caja.getAnimations().map((una) => una.animationName), ["alto"]);
    cerca(parseFloat(de(caja, "height")), 50);
    await espera(120);
    igual(sucesos.filter((suceso) => suceso.startsWith("ancho")), ["ancho start", "ancho end"]);
    caja.style.animation = "alto 100s linear -50s, ancho 100s";
    igual(caja.getAnimations().map((una) => una.animationName), ["alto", "ancho"]);
  },
  async "animation-play-state y pause()"() {
    const caja = nuevo("animation: ancho 100s linear");
    const [una] = caja.getAnimations();
    igual(una.playState, "running");
    caja.style.animationPlayState = "paused";
    igual(una.playState, "paused");
    caja.style.animationPlayState = "running";
    igual(una.playState, "running");
    una.currentTime = 30000;
    caja.style.animationPlayState = "paused";
    igual(una.playState, "paused");
    cerca(una.currentTime, 30000, 200);
    una.play();
    igual(una.playState, "running");
    caja.style.animationPlayState = "running";
    caja.style.animationPlayState = "paused";
    igual(una.playState, "running");
    cerca(parseFloat(de(caja, "width")), 30, 0.5);
  },
  async "velocidad y marcha atrás"() {
    const caja = nuevo("animation: ancho 1s linear 4s forwards");
    const sucesos = apunta(caja);
    const [una] = caja.getAnimations();
    una.playbackRate = 100;
    await una.finished;
    await espera(40);
    igual([sucesos, de(caja, "width")], [["ancho start", "ancho end"], "100px"]);
    una.playbackRate = 1;
    una.reverse();
    igual(una.playState, "running");
    await espera(60);
    const ancho = parseFloat(de(caja, "width"));
    if (!(ancho < 100 && ancho > 50)) throw new Error(ancho);
  },
  async "cambiarle el efecto"() {
    const caja = nuevo("animation: ancho 100s linear -50s");
    const [una] = caja.getAnimations();
    una.pause();
    una.currentTime = 50000;
    una.effect.setKeyframes({ height: ["0px", "10px"] });
    igual([de(caja, "width") === "50px", de(caja, "height")], [false, "0px"]);
    una.currentTime = 0;
    una.effect.updateTiming({ delay: 0, duration: 1000 });
    una.currentTime = 500;
    igual(de(caja, "height"), "5px");
    caja.style.animation = "";
    igual([una.playState, de(caja, "height")], ["idle", "0px"]);
  },
  async "orden, pseudoelementos y sombra"() {
    const padre = nuevo("", "antes");
    const hijo = document.createElement("i");
    padre.append(hijo);
    hijo.style.cssText = "display: block; width: 0px; opacity: 0; transition: all 100s";
    de(hijo, "width");
    hijo.animate({ color: "red" }, 100000);
    hijo.style.width = "10px";
    hijo.style.opacity = 1;
    const nombre = (una) => una.transitionProperty ?? una.animationName ?? "script";
    igual(padre.getAnimations().map(nombre), []);
    igual(padre.getAnimations({ subtree: true }).map(nombre), ["opacity", "width", "alto", "script"]);
    igual(padre.getAnimations({ pseudoElement: "::before" }).map((una) => una.effect.pseudoElement), ["::before"]);
    const [antes] = padre.getAnimations({ pseudoElement: "::before" });
    antes.pause();
    antes.currentTime = 25000;
    igual(de(padre, "height", "::before"), "25px");
    const sombra = padre.attachShadow({ mode: "open" });
    sombra.innerHTML = "<b style='display: block'></b>";
    sombra.firstChild.animate({ opacity: 0 }, 100000);
    igual([sombra.getAnimations().length, document.getAnimations().some((una) => sombra.contains(una.effect.target))], [1, false]);
  },
  async "animate() con variables"() {
    for (const inherits of [false, true]) CSS.registerProperty({ name: inherits ? "--her" : "--largo", syntax: "<length>", inherits, initialValue: "0px" });
    const padre = nuevo();
    const hijo = document.createElement("div");
    padre.append(hijo);
    hijo.style.width = "var(--her)";
    padre.style.width = "var(--largo)";
    const una = padre.animate({ "--largo": ["0px", "100px"], "--her": ["50px", "150px"], "--suelta": ["a", "b"] }, 1000);
    una.pause();
    una.currentTime = 250;
    igual([de(padre, "--largo"), de(padre, "width"), de(hijo, "--her"), de(hijo, "width"), de(padre, "--suelta")], ["25px", "25px", "75px", "75px", "a"]);
    una.currentTime = 750;
    igual([de(padre, "width"), de(hijo, "width"), de(padre, "--suelta")], ["75px", "125px", "b"]);
    igual(una.effect.getKeyframes()[0]["--largo"], "0px");
    una.cancel();
    igual([de(padre, "width"), de(hijo, "width")], ["0px", "0px"]);
    padre.style.transition = "--largo 100s linear -50s";
    de(padre, "width");
    padre.style.setProperty("--largo", "80px");
    igual(padre.getAnimations()[0].transitionProperty, "--largo");
    cerca(parseFloat(de(padre, "width")), 40);
  },
  async "animate() no abre transiciones"() {
    const caja = nuevo("opacity: 0; transition: all 1s");
    const sucesos = apunta(caja);
    const una = caja.animate({ opacity: [0, 1] }, 1000);
    una.pause();
    for (const tiempo of [500, 800]) {
      una.currentTime = tiempo;
      igual([de(caja, "opacity"), caja.getAnimations().length], [String(tiempo / 1000), 1]);
    }
    una.cancel();
    igual([de(caja, "opacity"), caja.getAnimations()], ["0", []]);
    await espera(50);
    igual(sucesos, []);
    caja.style.opacity = 1;
    igual(caja.getAnimations().map((otra) => otra.transitionProperty), ["opacity"]);
  },
  async "las que duran cero también avisan"() {
    for (const repite of ["1", "infinite"]) {
      const caja = nuevo();
      const sucesos = apunta(caja);
      caja.style.animation = `ancho 0s ${repite} forwards`;
      igual(de(caja, "width"), "100px");
      await espera(60);
      igual([sucesos, de(caja, "width")], [["ancho start", "ancho end"], "100px"]);
    }
    const sin = nuevo("width: 7px; animation: ancho 0s");
    igual(de(sin, "width"), "7px");
  },
  async "con miles no se atasca"() {
    const cajas = Array.from({ length: 1500 }, () => {
      const caja = document.createElement("div");
      caja.style.animation = "ancho 30ms both";
      return caja;
    });
    const todas = nuevo();
    todas.append(...cajas);
    const inicio = performance.now();
    await Promise.all(todas.getAnimations({ subtree: true }).map((una) => una.finished));
    igual(todas.getAnimations({ subtree: true }).length, 1500);
    const tarda = performance.now() - inicio;
    if (tarda > 5000) throw new Error(`${tarda} ms`);
    todas.remove();
  },
  async "registrar una variable cambia lo ya calculado"() {
    const padre = nuevo("--azul: 5");
    const hijo = document.createElement("div");
    padre.append(hijo);
    hijo.style.color = "var(--tinta)";
    igual([de(hijo, "color"), de(hijo, "--azul")], ["rgb(0, 0, 0)", "5"]);
    CSS.registerProperty({ name: "--tinta", syntax: "<color>", inherits: true, initialValue: "red" });
    igual(de(hijo, "color"), "rgb(255, 0, 0)");
    CSS.registerProperty({ name: "--azul", syntax: "<color>", inherits: false, initialValue: "blue" });
    igual([de(padre, "--azul"), de(hijo, "--azul")], ["rgb(0, 0, 255)", "rgb(0, 0, 255)"]);
    CSS.registerProperty({ name: "--pulgada", syntax: "<length>", inherits: false, initialValue: "1in" });
    igual(de(hijo, "--pulgada"), "96px");
  },
  async "al quitar una, todo vuelve a su sitio"() {
    const estilo = document.createElement("style");
    estilo.textContent = `
      @keyframes q-mueve { from { transform: translateX(0px) } to { transform: translateX(100px) } }
      @keyframes q-apaga { from { opacity: 1 } to { opacity: 0 } }
      .q-las-dos, .q-pseudo::before { animation: 1s linear -0.5s infinite paused; animation-name: q-mueve, q-apaga }
      .q-otra { animation: q-apaga 1s linear -0.5s infinite paused }
      .q-llena { animation: q-apaga 1s linear -5s forwards }
      .q-texto::before { content: "x"; display: block }
    `;
    document.head.append(estilo);
    const ver = (caja, pseudo) => [de(caja, "transform", pseudo), de(caja, "opacity", pseudo)];
    const medio = ["matrix(1, 0, 0, 1, 50, 0)", "0.5"];
    const caja = nuevo("width: 20px; height: 20px", "q-las-dos");
    igual(ver(caja), medio);
    caja.className = "q-otra";
    igual([ver(caja), caja.getAnimations().length], [["none", "0.5"], 1]);
    caja.className = "";
    igual([ver(caja), caja.getAnimations().length], [["none", "1"], 0]);
    // También desde el atributo `style`, y con una que ya había terminado.
    caja.style.animation = "q-mueve 1s linear -0.5s infinite paused";
    igual(ver(caja), [medio[0], "1"]);
    caja.style.animation = "";
    igual(ver(caja), ["none", "1"]);
    caja.className = "q-llena";
    await espera(60);
    igual(ver(caja), ["none", "0"]);
    caja.className = "";
    igual(ver(caja), ["none", "1"]);
    const otra = nuevo("width: 20px; height: 20px", "q-texto q-pseudo");
    igual(ver(otra, "::before"), medio);
    otra.className = "q-texto";
    igual(ver(otra, "::before"), ["none", "1"]);
  },
  async "lo que solo se mueve no rehace el dibujo"() {
    const caja = nuevo("position: relative; width: 200px; height: 100px; overflow: hidden");
    const punto = document.createElement("div");
    punto.style.cssText = "position: absolute; left: 0; top: 0; width: 20px; height: 20px";
    caja.append(punto);
    const hijo = document.createElement("div");
    hijo.style.cssText = "width: 10px; height: 10px";
    punto.append(hijo);
    const { left, top } = caja.getBoundingClientRect();
    const fases = () => ServoTestUtils.forceLayout().phases.join();
    const mueve = (x, opacidad) => {
      punto.style.transform = `translateX(${x}px)`;
      punto.style.opacity = opacidad;
      return fases();
    };
    const completo = "BuiltStackingContextTree,BuiltDisplayList";
    const ligero = "UpdatedCompositedContent";
    fases();
    // El primer cambio pone la transformación donde no la había.
    igual(mueve(1, 0.9).endsWith(completo), true);
    igual([mueve(2, 0.8), mueve(3, 0.7)], [completo, completo]);
    igual([mueve(4, 0.6), mueve(50, 0.5)], [ligero, ligero]);
    // Otro valor que lo deja donde estaba no manda nada.
    punto.style.transform = "translateX(25px) translateX(25px)";
    igual(fases(), "");
    // Lo que se mide está al día, también dentro de lo que se mueve.
    igual([punto, hijo].map((e) => e.getBoundingClientRect().left - left), [50, 50]);
    igual([caja.scrollWidth, document.elementFromPoint(left + 55, top + 5) === hijo], [200, true]);
    // Salirse de la caja cambia cuánto se puede desplazar.
    igual([mueve(300, 0.5), caja.scrollWidth], [ligero, 320]);
    caja.scrollLeft = 1000;
    igual([caja.scrollLeft, punto.getBoundingClientRect().left - left], [120, 180]);
    // Con la caja desplazada, encoger el contenido la devuelve a su sitio.
    igual([mueve(100, 0.5), caja.scrollLeft], [completo, 0]);
    igual(mueve(110, 0.5), ligero);
    // Lo demás sí rehace el dibujo: otra propiedad, dejar de ser opaco o aplastarse del todo.
    punto.style.backgroundColor = "red";
    igual(mueve(120, 0.4), completo);
    igual([mueve(130, 1).includes("BuiltDisplayList"), mueve(130, 0.4).includes("BuiltDisplayList")], [true, true]);
    igual(mueve(140, 0.4), ligero);
    punto.style.transform = "scale(0)";
    igual([fases(), punto.getBoundingClientRect().width], [completo, 0]);
    punto.style.opacity = 0.3;
    igual(fases(), "");
    // Cuando se para, se dibuja una vez más sin animación.
    igual([mueve(150, 0.4), mueve(160, 0.4)], [completo, ligero]);
    await espera(400);
    igual(mueve(170, 0.4), completo);
    caja.remove();
  },
};
