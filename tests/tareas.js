const espera = (ms) => new Promise((bien) => setTimeout(bien, ms));
/** El nombre del fallo, o "bien" si no falla. */
const como = (promesa) => promesa.then(() => "bien", (e) => e?.name ?? e);

const casos = {
  async "cada prioridad en su orden"() {
    const orden = [];
    const pon = (nombre, priority) => scheduler.postTask(() => { orden.push(nombre); }, { priority });
    await Promise.all([
      pon("fondo1", "background"), pon("visible1", "user-visible"), pon("urgente1", "user-blocking"),
      pon("fondo2", "background"), pon("visible2"), pon("urgente2", "user-blocking"),
    ]);
    igual(orden, ["urgente1", "urgente2", "visible1", "visible2", "fondo1", "fondo2"]);
  },
  async "devuelve el resultado o el fallo"() {
    igual(await scheduler.postTask(() => 7), 7);
    igual(await scheduler.postTask(async () => { await null; return "luego"; }), "luego");
    igual(await como(scheduler.postTask(() => { throw new RangeError("no"); })), "RangeError");
    igual(await como(scheduler.postTask(async () => { throw "roto"; })), "roto");
    igual(await como(scheduler.postTask(() => {}, { priority: "altísima" })), "TypeError");
    igual(await como(scheduler.postTask(null)), "TypeError");
    igual(await como(scheduler.postTask(() => {}, { delay: -1 })), "TypeError");
  },
  async "esperar antes de empezar"() {
    const orden = [];
    const inicio = performance.now();
    const tarde = scheduler.postTask(() => { orden.push("tarde"); return performance.now() - inicio; }, { delay: 60, priority: "user-blocking" });
    await scheduler.postTask(() => { orden.push("ya"); }, { priority: "background" });
    const pasado = await tarde;
    igual(orden, ["ya", "tarde"]);
    if (!(pasado >= 59)) throw new Error(`a los ${pasado} ms`);
    // Una espera disparatada no rompe nada.
    const fin = new AbortController();
    const nunca = scheduler.postTask(() => {}, { delay: Number.MAX_SAFE_INTEGER, signal: fin.signal });
    fin.abort();
    igual(await como(nunca), "AbortError");
  },
  async "cancelar"() {
    let veces = 0;
    const fin = new TaskController();
    igual([fin instanceof AbortController, fin.signal instanceof TaskSignal, fin.signal instanceof AbortSignal], [true, true, true]);
    const opciones = { signal: fin.signal };
    const tareas = [scheduler.postTask(() => veces++, opciones), scheduler.postTask(() => veces++, { ...opciones, delay: 10 })];
    const ajena = scheduler.postTask(() => "sigue");
    fin.abort("basta");
    igual(await Promise.all(tareas.map(como)), ["basta", "basta"]);
    igual(await como(scheduler.postTask(() => veces++, opciones)), "basta");
    igual(await ajena, "sigue");
    await espera(30);
    igual(veces, 0);
    // Desde dentro todavía se puede; después ya no.
    const dentro = new AbortController();
    igual(await como(scheduler.postTask(() => { dentro.abort(); }, { signal: dentro.signal })), "AbortError");
    const tras = new AbortController();
    const hecha = scheduler.postTask(() => "hecha", { signal: tras.signal });
    igual(await hecha, "hecha");
    tras.abort();
    igual(await hecha, "hecha");
  },
  async "cambiar la prioridad sobre la marcha"() {
    const mando = new TaskController({ priority: "background" });
    const avisos = [];
    mando.signal.onprioritychange = (e) => {
      avisos.push(`${e.previousPriority} ${e.target.priority} ${e.constructor.name}`);
      try { mando.setPriority("user-visible"); } catch (error) { avisos.push(error.name); }
    };
    const orden = [];
    const tareas = [
      scheduler.postTask(() => { orden.push("mando"); }, { signal: mando.signal }),
      scheduler.postTask(() => { orden.push("fija"); }, { signal: mando.signal, priority: "background" }),
      scheduler.postTask(() => { orden.push("visible"); }),
    ];
    mando.setPriority("user-blocking");
    mando.setPriority("user-blocking");
    await Promise.all(tareas);
    igual(orden, ["mando", "visible", "fija"]);
    igual(avisos, ["background user-blocking TaskPriorityChangeEvent", "NotAllowedError"]);
    const e = new TaskPriorityChangeEvent("prioritychange", { previousPriority: "background" });
    igual([e.type, e.previousPriority, e.isTrusted], ["prioritychange", "background", false]);
  },
  async "juntar senales"() {
    const [manda, corta] = [new TaskController({ priority: "background" }), new AbortController()];
    const s = TaskSignal.any([corta.signal], { priority: manda.signal });
    igual([s instanceof TaskSignal, s.priority, TaskSignal.any([]).priority], [true, "background", "user-visible"]);
    let cambios = 0;
    s.addEventListener("prioritychange", () => cambios++);
    manda.setPriority("user-blocking");
    igual([s.priority, cambios], ["user-blocking", 1]);
    const tarea = scheduler.postTask(() => {}, { signal: s });
    manda.abort();
    igual(s.aborted, false);
    corta.abort();
    igual([s.aborted, await como(tarea)], [true, "AbortError"]);
    // Una señal de tarea también vale donde se espera una de cancelar, y al revés.
    const mando = new TaskController();
    const de = AbortSignal.any([mando.signal, new AbortController().signal]);
    mando.abort("ya");
    igual([de.aborted, de.reason, de instanceof TaskSignal], [true, "ya", false]);
    const cortada = new TaskController();
    cortada.abort();
    igual(await como(fetch("/nada", { signal: cortada.signal })), "AbortError");
  },
  async "yield sigue antes que lo nuevo y hereda"() {
    const orden = [];
    const a = scheduler.postTask(async () => {
      orden.push("a1");
      await scheduler.yield();
      orden.push("a2");
    });
    const b = scheduler.postTask(() => { orden.push("b"); });
    await Promise.all([a, b]);
    igual(orden, ["a1", "a2", "b"]);
    orden.length = 0;
    // La prioridad de fondo se hereda aunque haya promesas de por medio.
    await scheduler.postTask(async () => {
      await new Promise((bien) => queueMicrotask(bien));
      const tarea = scheduler.postTask(() => { orden.push("tarea"); });
      await scheduler.yield();
      orden.push("sigue");
      await tarea;
    }, { priority: "background" });
    igual(orden, ["tarea", "sigue"]);
    // También si la promesa ya estaba resuelta, en cualquiera de sus formas.
    for (const cosa of [() => null, () => Promise.resolve(), () => ({ then(f) { f(); } }), () => new Promise((f) => f(Promise.resolve()))]) {
      orden.length = 0;
      await scheduler.postTask(async () => {
        await cosa();
        const tarea = scheduler.postTask(() => { orden.push("tarea"); });
        await scheduler.yield();
        orden.push("sigue");
        await tarea;
      }, { priority: "background" });
      igual(orden, ["tarea", "sigue"]);
    }
    // Pero no la coge quien no sale de ella.
    orden.length = 0;
    let suelta;
    const fuera = new Promise((bien) => { suelta = bien; }).then(async () => {
      await scheduler.yield();
      orden.push("fuera");
    });
    await scheduler.postTask(() => suelta(), { priority: "background" });
    await Promise.all([scheduler.postTask(() => { orden.push("tarea"); }), fuera]);
    igual(orden, ["fuera", "tarea"]);
    // Y también que la cancelen.
    const fin = new AbortController();
    igual(await como(scheduler.postTask(async () => {
      fin.abort("fuera");
      await scheduler.yield();
      orden.push("no debería");
    }, { signal: fin.signal })), "fuera");
    igual(orden, ["fuera", "tarea"]);
  },
  async "yield no para los temporizadores"() {
    let sigue = true;
    const bucle = (async () => { let n = 0; while (sigue) { await scheduler.yield(); n++; } return n; })();
    await espera(40);
    await espera(0);
    sigue = false;
    if (!((await bucle) > 5)) throw new Error("yield casi no avanza");
  },
  async "en un worker"() {
    const codigo = `(async () => {
      const orden = [];
      await Promise.all(["background", "user-blocking", "user-visible"].map((priority) =>
        scheduler.postTask(() => { orden.push(priority); }, { priority })));
      await scheduler.yield();
      postMessage([orden, typeof TaskController, typeof TaskSignal, scheduler.constructor.name]);
    })()`;
    const obrero = new Worker(URL.createObjectURL(new Blob([codigo])));
    const dice = await new Promise((bien, mal) => {
      obrero.onmessage = (e) => bien(e.data);
      obrero.onerror = (e) => mal(new Error(e.message));
    });
    obrero.terminate();
    igual(dice, [["user-blocking", "user-visible", "background"], "function", "function", "Scheduler"]);
  },
  async "entre marcos y al quitarlos"() {
    const marco = document.body.appendChild(document.createElement("iframe"));
    const orden = [];
    const otro = marco.contentWindow.scheduler;
    igual(otro === scheduler, false);
    await Promise.all([
      scheduler.postTask(() => { orden.push("visible"); }),
      otro.postTask(() => { orden.push("urgente"); }, { priority: "user-blocking" }),
    ]);
    igual(orden, ["urgente", "visible"]);
    let corre = false;
    otro.postTask(() => { corre = true; });
    marco.remove();
    igual(await scheduler.postTask(() => "sigue", { priority: "background" }), "sigue");
    await espera(20);
    igual(corre, false);
    igual([await como(otro.postTask(() => {})), await como(otro.yield())], ["NotSupportedError", "NotSupportedError"]);
  },
  async "muchas tareas"() {
    const n = 20000;
    const inicio = performance.now();
    let hechas = 0;
    const mando = new TaskController();
    await Promise.all(Array.from({ length: n }, (_, i) =>
      scheduler.postTask(() => { hechas++; }, i % 2 ? { signal: mando.signal } : {})));
    igual(hechas, n);
    const tarda = performance.now() - inicio;
    if (tarda > 4000) throw new Error(`${tarda} ms`);
  },
  async "scheduler se puede cambiar"() {
    const de_verdad = scheduler;
    igual([typeof SchedulingState, "scheduler" in window], ["undefined", true]);
    window.scheduler = 3;
    igual(scheduler, 3);
    window.scheduler = de_verdad;
  },
  async "requestIdleCallback espera a que no haya nada que hacer"() {
    let quedan = 8;
    const atareada = () => {
      const fin = performance.now() + 40;
      while (performance.now() < fin);
      if (--quedan > 0) setTimeout(atareada);
    };
    const orden = [];
    const pide = (nombre, opciones) => new Promise((bien) => requestIdleCallback((plazo) => {
      orden.push(nombre);
      bien([quedan, plazo.didTimeout, plazo.timeRemaining() > 0]);
    }, opciones));
    setTimeout(atareada);
    const antes = performance.now();
    const todas = [pide("a"), pide("b", { timeout: 60000 }), pide("con prisa", { timeout: 120 }), pide("c")];
    const [a, b, prisa, c] = await Promise.all(todas);
    igual([a, b, c], Array(3).fill([0, false, true]));
    igual([prisa[0] > 0, prisa[1], prisa[2]], [true, true, false]);
    igual(orden, ["con prisa", "a", "b", "c"]);
    if (performance.now() - antes > 1000) throw new Error("demasiado tarde");
  },
  async "requestIdleCallback no espera para siempre"() {
    let sigue = true;
    const atareada = () => {
      const fin = performance.now() + 40;
      while (performance.now() < fin);
      if (sigue) setTimeout(atareada);
    };
    atareada();
    const antes = performance.now();
    const salta = cancelIdleCallback(requestIdleCallback(() => { throw new Error("cancelada"); }));
    const plazo = await new Promise((bien) => requestIdleCallback((plazo) => bien(plazo.didTimeout)));
    sigue = false;
    const tarda = performance.now() - antes;
    igual([salta, plazo, tarda > 500 && tarda < 2000], [undefined, false, true]);
  },
  async "un temporizador ligero no retrasa requestIdleCallback"() {
    const ligero = setInterval(() => {}, 1);
    const antes = performance.now();
    for (let i = 0; i < 10; i++) await new Promise((bien) => requestIdleCallback(bien));
    clearInterval(ligero);
    const tarda = performance.now() - antes;
    if (tarda > 700) throw new Error(`${tarda} ms`);
  },
};
