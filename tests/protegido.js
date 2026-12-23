// Casos de protegido.rs que no necesitan conexión.
const acceso = (cambios) => navigator.requestMediaKeySystemAccess(SISTEMA, pedido(cambios));

const casos = {
  async "concede lo que se puede y lo cuenta"() {
    const concedido = await acceso({
      label: "una",
      audioCapabilities: [
        { contentType: AAC, robustness: "SW_SECURE_CRYPTO" },
        { contentType: AAC, robustness: "2000" },
      ],
    });
    igual(concedido.keySystem, SISTEMA);
    const { label, initDataTypes, audioCapabilities, distinctiveIdentifier, sessionTypes } =
      concedido.getConfiguration();
    igual([label, initDataTypes, audioCapabilities.length], ["una", ["cenc"], 1]);
    igual([audioCapabilities[0].contentType, audioCapabilities[0].robustness], [AAC, "2000"]);
    igual([distinctiveIdentifier, sessionTypes], ["required", ["temporary"]]);
  },
  async "elige la primera opción que vale"() {
    const [mala] = pedido({ label: "mala", initDataTypes: ["webm"] });
    const [buena] = pedido({ label: "buena" });
    const concedido = await navigator.requestMediaKeySystemAccess(SISTEMA, [mala, buena]);
    igual(concedido.getConfiguration().label, "buena");
  },
  async "rechaza lo que no puede"() {
    const otro = (sistema) => navigator.requestMediaKeySystemAccess(sistema, pedido());
    igual(await nombreDelError(() => otro("com.widevine.alpha")), "NotSupportedError");
    igual(await nombreDelError(() => otro("com.apple.fps")), "NotSupportedError");
    for (const cambios of [
      { sessionTypes: ["persistent-license"] },
      { distinctiveIdentifier: "not-allowed" },
      { persistentState: "not-allowed" },
      { audioCapabilities: [] },
      { audioCapabilities: [{ contentType: AAC, encryptionScheme: "cbcs" }] },
    ]) igual(await nombreDelError(() => acceso(cambios)), "NotSupportedError");
  },
  async "un marco de otro sitio necesita permiso"() {
    const puede = (politica) => {
      const marco = document.createElement("iframe");
      if (politica) marco.allow = politica;
      document.body.append(marco);
      return marco.contentWindow.navigator.requestMediaKeySystemAccess(SISTEMA, pedido());
    };
    igual(await nombreDelError(() => puede("encrypted-media 'none'")), "SecurityError");
    igual(await nombreDelError(() => puede("")), "ninguno");
  },
  async "rechaza peticiones vacías"() {
    igual(await nombreDelError(() => navigator.requestMediaKeySystemAccess("", pedido())), "TypeError");
    igual(await nombreDelError(() => navigator.requestMediaKeySystemAccess(SISTEMA, [])), "TypeError");
  },
  // Como al restaurar varias pestañas del mismo sitio: cada petición tiene su propio hilo.
  async "claves pedidas a la vez"() {
    const una = async () => (await acceso()).createMediaKeys();
    igual((await Promise.all(Array.from({ length: 24 }, una))).length, 24);
  },

  async "sesión recién creada"() {
    const claves = await (await acceso()).createMediaKeys();
    const sesion = claves.createSession();
    igual([sesion.sessionId, Number.isNaN(sesion.expiration)], ["", true]);
    igual([sesion.keyStatuses.size, [...sesion.keyStatuses].length], [0, 0]);
    igual(sesion.keyStatuses.get(new Uint8Array(16)) === undefined, true);
    igual(await nombreDelError(() => sesion.update(new Uint8Array(4))), "InvalidStateError");
    igual(await nombreDelError(() => sesion.close()), "InvalidStateError");
    igual(await nombreDelError(() => claves.createSession("persistent-license")), "NotSupportedError");
  },
  async "datos de inicio que no valen"() {
    const claves = await (await acceso()).createMediaKeys();
    const pide = (tipo, datos) => nombreDelError(() => claves.createSession().generateRequest(tipo, datos));
    igual(await pide("", new Uint8Array(4)), "TypeError");
    igual(await pide("cenc", new Uint8Array(0)), "TypeError");
    igual(await pide("webm", new Uint8Array(4)), "NotSupportedError");
    igual(await pide("cenc", new Uint8Array([1, 2, 3, 4])), "TypeError");
  },
  async "pide la licencia y se cierra"() {
    const claves = await (await acceso()).createMediaKeys();
    const sesion = claves.createSession();
    let resuelta = false;
    const mensaje = suceso(sesion, "message").then((e) => [e, resuelta]);
    await sesion.generateRequest("cenc", await datosDeInicio());
    resuelta = true;
    igual(sesion.sessionId !== "", true);
    const [aviso, antes] = await mensaje;
    igual([aviso.messageType, aviso.message instanceof ArrayBuffer, antes], ["license-request", true, true]);
    igual(new TextDecoder("utf-16le").decode(aviso.message).includes("<Challenge"), true);
    igual(await nombreDelError(() => sesion.generateRequest("cenc", new Uint8Array(4))), "InvalidStateError");
    igual(await nombreDelError(() => sesion.update(new Uint8Array([1, 2, 3]))), "TypeError");
    await sesion.close();
    igual(await sesion.closed, "closed-by-application");
    await sesion.close();
  },
  async "claves de un reproductor"() {
    const audio = document.createElement("audio");
    igual(audio.mediaKeys, null);
    const claves = await (await acceso()).createMediaKeys();
    await audio.setMediaKeys(claves);
    igual(audio.mediaKeys === claves, true);
    await audio.setMediaKeys(null);
    igual(audio.mediaKeys, null);
  },
  async "avisa de que está cifrado"() {
    const audio = document.createElement("audio");
    const medios = new MediaSource();
    audio.src = URL.createObjectURL(medios);
    await suceso(medios, "sourceopen");
    const cifrado = suceso(audio, "encrypted");
    medios.addSourceBuffer(AAC).appendBuffer(await sonido());
    const aviso = await cifrado;
    igual([aviso.initDataType, aviso.initData.byteLength], ["cenc", (await datosDeInicio()).length]);
  },
  async "los sucesos se pueden crear"() {
    const uno = new MediaKeyMessageEvent("message", { messageType: "license-renewal", message: new ArrayBuffer(3) });
    igual([uno.type, uno.messageType, uno.message.byteLength], ["message", "license-renewal", 3]);
    const otro = new MediaEncryptedEvent("encrypted");
    igual([otro.initDataType, otro.initData], ["", null]);
  },
};
