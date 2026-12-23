const RITMO = 48000;
const espera = (ms) => new Promise((bien) => setTimeout(bien, ms));
const como = async (hacer) => { try { await hacer(); return "bien"; } catch (e) { return e?.name ?? e; } };
const evento = (quien, nombre) => new Promise((bien, mal) => {
  quien.addEventListener(nombre, bien, { once: true });
  setTimeout(() => mal(new Error(`no ha llegado ${nombre}`)), 5000);
});
const modulo = (codigo) => URL.createObjectURL(new Blob([codigo], { type: "text/javascript" }));
/** Un contexto que calcula `bloques` bloques sin sonar, con los procesadores de `codigo`. */
const nuevo = async (codigo, bloques = 4, canales = 1) => {
  const contexto = new OfflineAudioContext(canales, 128 * bloques, RITMO);
  await contexto.audioWorklet.addModule(modulo(codigo));
  return contexto;
};
const clase = (nombre, cuerpo) => `registerProcessor("${nombre}", class extends AudioWorkletProcessor { ${cuerpo} });`;
const constante = (contexto, valor) => {
  const fuente = new ConstantSourceNode(contexto, { offset: valor });
  fuente.start();
  return fuente;
};

const DOBLE = clase("doble", `
  process([entrada], [salida]) {
    for (let c = 0; c < entrada.length; c++) for (let i = 0; i < 128; i++) salida[c][i] = 2 * entrada[c][i];
    return false;
  }`);

const casos = {
  async "calcula a partir de la entrada"() {
    const contexto = await nuevo(DOBLE, 4, 2);
    const nodo = new AudioWorkletNode(contexto, "doble");
    igual([nodo.numberOfInputs, nodo.numberOfOutputs, nodo.channelCount, nodo.parameters.size], [1, 1, 2, 0]);
    // La salida tiene los canales de la entrada.
    const union = new ChannelMergerNode(contexto, { numberOfInputs: 2 });
    constante(contexto, 0.25).connect(union, 0, 0);
    constante(contexto, -0.125).connect(union, 0, 1);
    union.connect(nodo).connect(contexto.destination);
    const sonido = await contexto.startRendering();
    igual([0, 1].map((canal) => [0, 200, 511].map((i) => sonido.getChannelData(canal)[i])), [[0.5, 0.5, 0.5], [-0.25, -0.25, -0.25]]);
  },
  async "genera sin entrada mientras quiera"() {
    const contexto = await nuevo(clase("cuenta", `
      process(entradas, [[canal]]) {
        for (let i = 0; i < 128; i++) canal[i] = (currentFrame + i) / 1024;
        return currentFrame < 128;
      }`));
    new AudioWorkletNode(contexto, "cuenta").connect(contexto.destination);
    const datos = (await contexto.startRendering()).getChannelData(0);
    igual([datos[1], datos[255], datos[256], datos[511]], [1 / 1024, 255 / 1024, 0, 0]);
  },
  async "los parámetros"() {
    const contexto = await nuevo(clase("parametros", `
      static get parameterDescriptors() {
        return [
          { name: "nivel", defaultValue: 0.5, minValue: 0, maxValue: 1 },
          { name: "tono", defaultValue: 3, automationRate: "k-rate" },
        ];
      }
      process(entradas, [[canal]], parametros) {
        const { nivel, tono } = parametros;
        this.port.postMessage([Object.keys(parametros).join(), nivel.length, tono.length, tono[0], Object.isFrozen(parametros)]);
        for (let i = 0; i < 128; i++) canal[i] = nivel.length > 1 ? nivel[i] : nivel[0];
        return true;
      }`), 2);
    const nodo = new AudioWorkletNode(contexto, "parametros", { parameterData: { tono: 7, otro: 1 } });
    const nivel = nodo.parameters.get("nivel");
    igual([...nodo.parameters.keys()], ["nivel", "tono"]);
    igual([nivel instanceof AudioParam, nivel.defaultValue, nivel.minValue, nivel.maxValue, nivel.automationRate], [true, 0.5, 0, 1, "a-rate"]);
    igual([nodo.parameters.get("tono").automationRate, nodo.parameters.has("otro")], ["k-rate", false]);
    nivel.setValueAtTime(1, 128 / RITMO).linearRampToValueAtTime(0, 256 / RITMO);
    const llegan = [];
    nodo.port.onmessage = ({ data }) => llegan.push(data);
    nodo.connect(contexto.destination);
    const datos = (await contexto.startRendering()).getChannelData(0);
    igual([datos[0], datos[127], datos[128]], [0.5, 0.5, 1]);
    if (Math.abs(datos[192] - 0.5) > 0.02) throw new Error(`a mitad de la bajada vale ${datos[192]}`);
    await espera(200);
    igual(llegan, [["nivel,tono", 1, 1, 7, true], ["nivel,tono", 128, 1, 7, true]]);
  },
  async "un nodo conectado a un parámetro"() {
    const contexto = await nuevo(clase("copia", `
      static parameterDescriptors = [{ name: "valor", defaultValue: 0 }];
      process(entradas, [[canal]], { valor }) { canal.fill(valor[0]); return true; }`));
    const nodo = new AudioWorkletNode(contexto, "copia");
    constante(contexto, 0.75).connect(nodo.parameters.get("valor"));
    nodo.connect(contexto.destination);
    igual((await contexto.startRendering()).getChannelData(0)[300], 0.75);
  },
  async "mensajes y opciones"() {
    const contexto = await nuevo(clase("eco", `
      constructor(opciones) {
        super(opciones);
        const { numberOfInputs, outputChannelCount, processorOptions } = opciones;
        this.port.postMessage({ numberOfInputs, outputChannelCount, processorOptions, ritmo: sampleRate, bloque: renderQuantumSize });
        this.port.onmessage = ({ data }) => this.port.postMessage(["eco", data]);
      }
      process() { return true; }`));
    const nodo = new AudioWorkletNode(contexto, "eco", { numberOfInputs: 0, outputChannelCount: [2], processorOptions: { lista: [1, 2], texto: "hola" } });
    const llegan = [];
    const dos = new Promise((bien) => { nodo.port.onmessage = ({ data }) => { llegan.push(data); if (llegan.length === 2) bien(); }; });
    nodo.port.postMessage(new Float32Array([1, 2]));
    await Promise.race([dos, espera(4000)]);
    igual(llegan[0], { numberOfInputs: 0, outputChannelCount: [2], processorOptions: { lista: [1, 2], texto: "hola" }, ritmo: RITMO, bloque: 128 });
    igual([llegan[1][0], [...llegan[1][1]]], ["eco", [1, 2]]);
  },
  async "entradas y salidas"() {
    const contexto = await nuevo(clase("formas", `
      process(entradas, salidas) {
        this.port.postMessage([entradas.map((e) => e.length), salidas.map((s) => s.length), Object.isFrozen(entradas) && Object.isFrozen(salidas[0]), this.antes === salidas]);
        this.antes = salidas;
        return true;
      }`), 2);
    const nodo = new AudioWorkletNode(contexto, "formas", { numberOfInputs: 2, numberOfOutputs: 2, outputChannelCount: [1, 3] });
    constante(contexto, 1).connect(nodo, 0, 1);
    const llegan = [];
    nodo.port.onmessage = ({ data }) => llegan.push(data);
    // Trabaja aunque no esté conectado a nada.
    await contexto.startRendering();
    await espera(200);
    igual(llegan, [[[0, 1], [1, 3], true, false], [[0, 1], [1, 3], true, true]]);
  },
  async "un fallo se cuenta y deja de sonar"() {
    const contexto = await nuevo(
      clase("rompe", `process(e, [[canal]]) { canal.fill(1); if (currentFrame >= 128) throw new Error("se ha roto"); return true; }`) +
      clase("nace mal", `constructor() { super(); throw new RangeError("de salida"); }`) +
      clase("sin nada", ``));
    const nodo = new AudioWorkletNode(contexto, "rompe");
    nodo.connect(contexto.destination);
    const avisos = [
      evento(nodo, "processorerror"),
      evento(new AudioWorkletNode(contexto, "nace mal"), "processorerror"),
      evento(new AudioWorkletNode(contexto, "sin nada"), "processorerror"),
    ];
    const datos = (await contexto.startRendering()).getChannelData(0);
    igual([datos[0], datos[127], datos[128], datos[511]], [1, 1, 0, 0]);
    const [roto, mal, sin] = await Promise.all(avisos);
    igual([roto instanceof ErrorEvent, roto.message.includes("se ha roto"), mal.message.includes("de salida"), sin.message.includes("process")], [true, true, true, true]);
  },
  async "lo que no se puede"() {
    const contexto = await nuevo(DOBLE);
    igual(await como(() => new AudioWorkletNode(contexto, "nadie")), "InvalidStateError");
    igual(await como(() => new AudioWorkletNode(contexto, "doble", { numberOfInputs: 0, numberOfOutputs: 0 })), "NotSupportedError");
    igual(await como(() => new AudioWorkletNode(contexto, "doble", { outputChannelCount: [1, 1] })), "IndexSizeError");
    igual(await como(() => new AudioWorkletNode(contexto, "doble", { outputChannelCount: [0] })), "NotSupportedError");
    igual(await como(() => new AudioWorkletNode(contexto, "doble", { processorOptions: { f() {} } })), "DataCloneError");
    igual(await como(() => contexto.audioWorklet.addModule(modulo("esto no es código"))), "AbortError");
    igual(await como(() => contexto.audioWorklet.addModule("/no-existe.js")), "AbortError");
    // Lo que no existe en el hilo del sonido no se puede recibir allí.
    const ajeno = new AudioWorkletNode(contexto, "doble", { processorOptions: { trozo: new Blob(["x"]) } });
    igual((await evento(ajeno, "processorerror")) instanceof ErrorEvent, true);
    const { port } = new AudioWorkletNode(await nuevo(clase("registro", `
      constructor() {
        super();
        const como = (hacer) => { try { hacer(); return "bien"; } catch (e) { return e.name; } };
        const con = (parameterDescriptors) => { const C = class {}; C.parameterDescriptors = parameterDescriptors; return C; };
        this.port.postMessage([
          como(() => registerProcessor("registro", class {})), como(() => registerProcessor("", class {})),
          como(() => registerProcessor("a", () => {})), como(() => new AudioWorkletProcessor()),
          como(() => registerProcessor("b", con([{ name: "x" }, { name: "x" }]))),
          como(() => registerProcessor("c", con([{ name: "x", defaultValue: 2, maxValue: 1 }]))),
          como(() => registerProcessor("d", con([{}]))),
          typeof window, typeof AudioWorkletGlobalScope, typeof WebAssembly, new Event("x").timeStamp,
        ]);
      }
      process() {}`)), "registro");
    const { data } = await new Promise((bien) => { port.onmessage = bien; });
    igual(data, ["NotSupportedError", "NotSupportedError", "TypeError", "TypeError", "NotSupportedError", "InvalidStateError", "TypeError", "undefined", "function", "object", 0]);
  },
  async "si la página se lleva la memoria, sigue"() {
    const contexto = await nuevo(clase("ladrón", `
      process(e, [[canal]]) {
        canal.fill(0.5);
        if (currentFrame === 128) this.port.postMessage(canal.buffer, [canal.buffer]);
        return true;
      }`));
    new AudioWorkletNode(contexto, "ladrón").connect(contexto.destination);
    const datos = (await contexto.startRendering()).getChannelData(0);
    igual([datos[0], datos[128], datos[256], datos[511]], [0.5, 0, 0.5, 0.5]);
  },
  async "varios a la vez y en cadena"() {
    const contexto = await nuevo(DOBLE, 400);
    let ultimo = constante(contexto, 1 / 1024);
    for (let i = 0; i < 10; i++) ultimo = ultimo.connect(new AudioWorkletNode(contexto, "doble"));
    ultimo.connect(contexto.destination);
    const datos = (await contexto.startRendering()).getChannelData(0);
    igual([datos[0], datos[25000], datos[51199]], [1, 1, 1]);
  },
  async "en directo no se para aunque el código tarde"() {
    const contexto = new AudioContext();
    await contexto.audioWorklet.addModule(modulo(
      clase("lento", `process() { if (!this.ya) { this.ya = true; const fin = Date.now() + 600; while (Date.now() < fin); this.port.postMessage("ya"); } return true; }`) +
      clase("vivo", `process(e, [[c]]) { this.n = (this.n ?? 0) + 1; if (this.n === 50) this.port.postMessage(currentTime); return true; }`)));
    await contexto.resume();
    const vivo = new AudioWorkletNode(contexto, "vivo");
    const listo = new Promise((bien) => { vivo.port.onmessage = bien; });
    await Promise.race([listo, espera(3000).then(() => { throw new Error("no trabaja en directo"); })]);
    const lento = new AudioWorkletNode(contexto, "lento");
    lento.connect(contexto.destination);
    // Mientras el código está ocupado, la página puede seguir preguntando la hora.
    let peor = 0;
    const antes = contexto.currentTime;
    for (let i = 0; i < 20; i++) {
      const inicio = performance.now();
      contexto.currentTime;
      peor = Math.max(peor, performance.now() - inicio);
      await espera(15);
    }
    if (peor > 200) throw new Error(`la página ha esperado ${peor} ms`);
    await espera(600);
    if (!(contexto.currentTime > antes + 0.2)) throw new Error("el tiempo se ha parado");
    await contexto.close();
  },
};
