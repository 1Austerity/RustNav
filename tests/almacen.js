const nombre = () => `prueba-${Math.random()}`;
const abre = () => caches.open(nombre());
const texto = async (respuesta) => respuesta && respuesta.text();
const como = async (hacer) => { try { await hacer(); return "bien"; } catch (e) { return e.name; } };

const casos = {
  async "guarda y devuelve una respuesta entera"() {
    const caja = await abre();
    const datos = Uint8Array.from({ length: 300000 }, (_, i) => i % 251);
    const original = new Response(datos, { status: 201, statusText: "Hecho", headers: { "Content-Type": "application/wasm", "X-Uno": "1" } });
    igual(await caja.put("/juego.wasm?v=1", original), undefined);
    igual(original.bodyUsed, true);
    const copia = await caja.match("/juego.wasm?v=1");
    igual([copia.status, copia.statusText, copia.ok, copia.type, copia.headers.get("content-type"), copia.headers.get("x-uno")],
      [201, "Hecho", true, "default", "application/wasm", "1"]);
    const hay = new Uint8Array(await copia.arrayBuffer());
    igual([hay.length, hay.every((v, i) => v === i % 251)], [300000, true]);
    // Las cabeceras de lo guardado no se cambian, y cada consulta da un cuerpo sin leer.
    igual(await como(() => copia.headers.set("x-uno", "2")), "TypeError");
    igual((await (await caja.match("/juego.wasm?v=1")).arrayBuffer()).byteLength, 300000);
    igual(await caja.match("/otro"), undefined);
  },
  async "busca como dice la norma"() {
    const caja = await abre();
    for (const v of [1, 2]) await caja.put(`/p?v=${v}`, new Response(`v${v}`));
    igual(await caja.match("/p"), undefined);
    igual(await texto(await caja.match("/p", { ignoreSearch: true })), "v1");
    igual(await Promise.all((await caja.matchAll("/p", { ignoreSearch: true })).map(texto)), ["v1", "v2"]);
    igual((await caja.matchAll()).length, 2);
    igual(await texto(await caja.match("/p?v=2#trozo")), "v2");
    igual(await caja.match(new Request("/p?v=1", { method: "HEAD" })), undefined);
    igual(await texto(await caja.match(new Request("/p?v=1", { method: "HEAD" }), { ignoreMethod: true })), "v1");
    const idioma = (cual) => new Request("/v", { headers: { "X-Idioma": cual } });
    for (const cual of ["es", "en"]) await caja.put(idioma(cual), new Response(cual, { headers: { Vary: "X-Idioma" } }));
    igual([await texto(await caja.match(idioma("en"))), await caja.match(idioma("fr")), await texto(await caja.match("/v", { ignoreVary: true }))], ["en", undefined, "es"]);
    igual((await caja.keys()).map((p) => [new URL(p.url).pathname, p.method, p.headers.get("x-idioma")]),
      [["/p", "GET", null], ["/p", "GET", null], ["/v", "GET", "es"], ["/v", "GET", "en"]]);
    igual((await caja.keys("/p", { ignoreSearch: true })).length, 2);
    igual([await caja.delete("/p?v=1"), await caja.delete("/p?v=1"), (await caja.keys()).length], [true, false, 3]);
  },
  async "add y addAll piden y guardan"() {
    const caja = await abre();
    igual(await caja.addAll(["/dato/uno", new Request("/dato/dos")]), undefined);
    const uno = await caja.match("/dato/uno");
    igual([uno.type, uno.url, uno.redirected, await uno.text(), await texto(await caja.match("/dato/dos"))],
      ["basic", new URL("/dato/uno", location).href, false, "/dato/uno", "/dato/dos"]);
    await caja.add("/dato/tres");
    igual(await caja.addAll([]), undefined);
    igual((await caja.keys()).length, 3);
    // Todas o ninguna.
    igual(await como(() => caja.addAll(["/dato/cuatro", "/falta"])), "TypeError");
    igual(await como(() => caja.addAll(["/dato/cinco", "/dato/cinco"])), "InvalidStateError");
    igual((await caja.keys()).length, 3);
  },
  async "rechaza lo que no se puede guardar"() {
    const caja = await abre(), usada = new Response("x");
    await usada.text();
    const intentos = [
      ["data:text/plain,x", new Response("x")],
      [new Request("/p", { method: "POST", body: "x" }), new Response("x")],
      ["/p", new Response("x", { status: 206 })],
      ["/p", new Response("x", { headers: { Vary: "Accept, *" } })],
      ["/p", usada],
    ];
    for (const [peticion, respuesta] of intentos) igual(await como(() => caja.put(peticion, respuesta)), "TypeError");
    igual(await como(() => caja.add(new Request("/p", { method: "POST" }))), "TypeError");
    igual((await caja.keys()).length, 0);
    igual(await caja.put("/vacia", new Response(null, { status: 204 })), undefined);
    const vacia = await caja.match("/vacia");
    igual([vacia.status, vacia.body, await vacia.text()], [204, null, ""]);
  },
  async "el conjunto de cachés"() {
    const [a, b] = [nombre(), nombre()];
    igual(await caches.has(a), false);
    await (await caches.open(a)).put(`/${a}`, new Response("a"));
    await (await caches.open(b)).put(`/${a}`, new Response("b"));
    igual([await caches.has(a), (await caches.keys()).filter((n) => n === a || n === b)], [true, [a, b]]);
    igual([await texto(await caches.match(`/${a}`)), await texto(await caches.match(`/${a}`, { cacheName: b })), await caches.match(`/${a}`, { cacheName: "no" })],
      ["a", "b", undefined]);
    igual([await caches.delete(a), await caches.delete(a), await caches.has(a)], [true, false, false]);
    igual(await texto(await caches.match(`/${a}`)), "b");
    igual([caches instanceof CacheStorage, await caches.open(b) instanceof Cache], [true, true]);
  },
  async "un trabajador comparte las cachés de su página"() {
    const cual = nombre();
    await (await caches.open(cual)).put("/de-la-pagina", new Response("hola"));
    const codigo = `onmessage = async ({ data: [cual, base] }) => {
      const caja = await caches.open(cual);
      const leido = await (await caja.match(base + "/de-la-pagina")).text();
      await caja.put(base + "/del-trabajador", new Response(leido + " y adiós"));
      postMessage(await caches.has(cual));
    };`;
    const trabajador = new Worker(URL.createObjectURL(new Blob([codigo])));
    const vuelta = new Promise((bien, mal) => { trabajador.onmessage = (e) => bien(e.data); trabajador.onerror = mal; });
    trabajador.postMessage([cual, location.origin]);
    igual(await vuelta, true);
    igual(await texto(await caches.match("/del-trabajador", { cacheName: cual })), "hola y adiós");
  },
  async "una página sin origen propio no guarda nada"() {
    const marco = Object.assign(document.createElement("iframe"), { sandbox: "allow-scripts" });
    const vuelta = new Promise((bien) => addEventListener("message", (e) => bien(e.data), { once: true }));
    marco.src = "/aislada";
    document.body.append(marco);
    igual(await vuelta, "SecurityError");
  },
  async "lo ocupado cuenta en la cuota"() {
    const caja = await abre(), antes = (await navigator.storage.estimate()).usage;
    await caja.put("/grande", new Response(new Uint8Array(2 << 20)));
    const crece = (await navigator.storage.estimate()).usage - antes;
    if (crece < 2 << 20) throw new Error(`solo crece ${crece}`);
  },
};
