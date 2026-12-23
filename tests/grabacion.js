const espera = (ms) => new Promise((bien) => setTimeout(bien, ms));
const cuadro = () => new Promise((bien) => requestAnimationFrame(bien));
const evento = (quien, nombre) => new Promise((bien, mal) => {
  quien.addEventListener(nombre, bien, { once: true });
  setTimeout(() => mal(new Error(`no ha llegado ${nombre}`)), 8000);
});
const como = (hacer) => { try { hacer(); return "bien"; } catch (e) { return e.name; } };
const cerca = (hay, debe, margen, que) => {
  if (!(Math.abs(hay - debe) <= margen)) throw new Error(`${que}: hay ${hay} y debe haber ${debe}`);
};
const lienzo = (ancho = 320, alto = 240) => Object.assign(document.createElement("canvas"), { width: ancho, height: alto });
/** Graba `flujo` mientras `hacer` trabaja y devuelve los trozos y los avisos, en orden. */
const grabar = async (flujo, opciones, hacer, tramo) => {
  const grabador = new MediaRecorder(flujo, opciones);
  const avisos = [], trozos = [];
  for (const nombre of ["start", "pause", "resume", "error", "stop"]) grabador.addEventListener(nombre, () => avisos.push(nombre));
  grabador.ondataavailable = (e) => { avisos.push("dataavailable"); trozos.push(e.data); };
  const fin = evento(grabador, "stop");
  if (tramo) grabador.start(tramo); else grabador.start();
  await hacer(grabador);
  if (grabador.state !== "inactive") grabador.stop();
  await fin;
  return { grabador, avisos, trozos, todo: new Blob(trozos, { type: grabador.mimeType }) };
};
/** Dibuja `ms` milisegundos, con `pintar(cuánto va, de 0 a 1)`. */
const dibujar = async (ms, pintar) => {
  const inicio = performance.now();
  for (let va = 0; va < 1; va = (performance.now() - inicio) / ms) { pintar(va); await cuadro(); }
};
const abrir = async (blob) => {
  const video = Object.assign(document.createElement("video"), { muted: true, src: URL.createObjectURL(blob) });
  document.body.append(video);
  await evento(video, "loadeddata");
  return video;
};
const punto = (video, x, y) => {
  const copia = lienzo(video.videoWidth, video.videoHeight).getContext("2d");
  copia.drawImage(video, 0, 0);
  return [...copia.getImageData(x, y, 1, 1).data].slice(0, 3);
};
const lienzoVacio = (video) => {
  const copia = lienzo().getContext("2d");
  copia.drawImage(video, 0, 0);
  return copia.getImageData(200, 150, 1, 1).data[3] === 0;
};
const color = (hay, debe, que) => hay.forEach((valor, i) => cerca(valor, debe[i], 40, `${que} (${hay})`));
const tono = (contexto, frecuencia) => {
  const fuente = new OscillatorNode(contexto, { frequency: frecuencia });
  fuente.start();
  return fuente;
};
/** Fuerza media y frecuencia (por los cruces por cero) de la parte central. */
const oir = async (blob) => {
  const contexto = new OfflineAudioContext(1, 1, 48000);
  const sonido = await contexto.decodeAudioData(await blob.arrayBuffer());
  const datos = sonido.getChannelData(0), desde = Math.floor(datos.length * 0.3), hasta = Math.floor(datos.length * 0.8);
  let suma = 0, cruces = 0;
  for (let i = desde + 1; i < hasta; i++) { suma += datos[i] ** 2; if (datos[i - 1] < 0 && datos[i] >= 0) cruces++; }
  return { dura: sonido.duration, fuerza: Math.sqrt(suma / (hasta - desde)), frecuencia: cruces / ((hasta - desde) / sonido.sampleRate) };
};

const casos = {
  "qué sabe grabar"() {
    const sabe = ["", "video/mp4", "audio/mp4", 'video/mp4;codecs="avc1.42E01E,mp4a.40.2"', "video/webm", "audio/ogg", "nada"].map((t) => MediaRecorder.isTypeSupported(t));
    igual(sabe, [true, true, true, true, false, false, false]);
    igual(como(() => new MediaRecorder(new MediaStream(), { mimeType: "video/webm" })), "NotSupportedError");
    igual(como(() => new MediaRecorder(new MediaStream()).start()), "NotSupportedError");
    const parado = new MediaRecorder(lienzo().captureStream(), { mimeType: "audio/mp4", bitsPerSecond: 1000000 });
    igual([parado.state, parado.mimeType, parado.audioBitsPerSecond, parado.videoBitsPerSecond], ["inactive", "audio/mp4", 100000, 900000]);
    igual(["pause", "resume", "requestData", "start"].map((que) => como(() => parado[que]())),
      ["InvalidStateError", "InvalidStateError", "InvalidStateError", "NotSupportedError"]);
    parado.stop();
  },
  "las pistas y el flujo"() {
    const dibujo = lienzo(), flujo = dibujo.captureStream(), [pista] = flujo.getTracks();
    igual([pista instanceof CanvasCaptureMediaStreamTrack, pista.canvas === dibujo, pista.kind, pista.readyState, pista.enabled, pista.muted, flujo.active],
      [true, true, "video", "live", true, false, true]);
    const copia = flujo.clone();
    igual([copia.id === flujo.id, copia.getTracks()[0] === pista, copia.getTracks()[0].id === pista.id, copia.getTracks()[0].canvas === dibujo, flujo.getTrackById(pista.id) === pista],
      [false, false, false, true, true]);
    pista.stop();
    igual([pista.readyState, flujo.active, copia.active, new MediaStream(flujo).getTracks()[0] === pista], ["ended", false, true, true]);
    igual(como(() => dibujo.captureStream(-1)), "NotSupportedError");
  },
  "BlobEvent"() {
    const data = new Blob(["hola"]);
    const aviso = new BlobEvent("x", { data, timecode: 12.5 });
    igual([aviso.data === data, aviso.timecode, aviso.type, aviso.bubbles, Number.isNaN(new BlobEvent("y", { data }).timecode)], [true, 12.5, "x", false, true]);
    igual(como(() => new BlobEvent("x", {})), "TypeError");
  },
  async "un lienzo 2D"() {
    const dibujo = lienzo(), pincel = dibujo.getContext("2d");
    const { grabador, avisos, trozos, todo } = await grabar(dibujo.captureStream(), {}, () => dibujar(1500, (va) => {
      pincel.fillStyle = va < 0.5 ? "rgb(220, 30, 30)" : "rgb(30, 60, 220)";
      pincel.fillRect(0, 0, 320, 240);
      pincel.fillStyle = "rgb(30, 200, 30)";
      pincel.fillRect(0, 0, 80, 60);
    }));
    igual([avisos, trozos.length, trozos[0].type, grabador.state], [["start", "dataavailable", "stop"], 1, "video/mp4;codecs=avc1.4d0028", "inactive"]);
    const video = await abrir(todo);
    igual([video.videoWidth, video.videoHeight], [320, 240]);
    // Nada más cargar ya hay una imagen que copiar, como para una miniatura.
    if (punto(video, 200, 150).join() === "0,0,0" && lienzoVacio(video)) throw new Error("recién cargado no se ve");
    cerca(video.duration, 1.5, 0.4, "duración");
    video.currentTime = 0.3;
    await evento(video, "seeked");
    color(punto(video, 200, 150), [220, 30, 30], "al principio");
    color(punto(video, 20, 20), [30, 200, 30], "la esquina de arriba");
    video.currentTime = 1.2;
    await evento(video, "seeked");
    color(punto(video, 200, 150), [30, 60, 220], "al final");
    video.remove();
  },
  async "un lienzo WebGL"() {
    const dibujo = lienzo(), gl = dibujo.getContext("webgl");
    const { todo } = await grabar(dibujo.captureStream(30), {}, () => dibujar(700, () => {
      gl.disable(gl.SCISSOR_TEST);
      gl.clearColor(1, 0.5, 0, 1);
      gl.clear(gl.COLOR_BUFFER_BIT);
      gl.enable(gl.SCISSOR_TEST);
      gl.scissor(0, 0, 100, 100);
      gl.clearColor(0, 0, 1, 1);
      gl.clear(gl.COLOR_BUFFER_BIT);
    }));
    const video = await abrir(todo);
    video.currentTime = 0.4;
    await evento(video, "seeked");
    color(punto(video, 200, 40), [255, 128, 0], "arriba");
    color(punto(video, 40, 200), [0, 0, 255], "abajo a la izquierda");
    video.remove();
  },
  async "solo cuando se pide"() {
    const dibujo = lienzo(), pincel = dibujo.getContext("2d"), flujo = dibujo.captureStream(0);
    const pinta = (de) => { pincel.fillStyle = de; pincel.fillRect(0, 0, 320, 240); };
    pinta("rgb(220, 30, 30)");
    const { todo } = await grabar(flujo, {}, async () => {
      await espera(300);
      pinta("rgb(30, 200, 30)");
      flujo.getVideoTracks()[0].requestFrame();
      await espera(300);
      pinta("rgb(30, 60, 220)");
      await espera(300);
    });
    const video = await abrir(todo);
    color(punto(video, 200, 150), [220, 30, 30], "lo que había");
    video.currentTime = 0.8;
    await evento(video, "seeked");
    color(punto(video, 200, 150), [30, 200, 30], "lo pedido");
    video.remove();
  },
  async "lo que suena"() {
    const contexto = new AudioContext(), salida = contexto.createMediaStreamDestination();
    await contexto.resume();
    tono(contexto, 440).connect(salida);
    const { todo } = await grabar(salida.stream, { audioBitsPerSecond: 96000 }, () => espera(1500));
    igual(todo.type, "audio/mp4;codecs=mp4a.40.2");
    const { dura, fuerza, frecuencia } = await oir(todo);
    cerca(dura, 1.5, 0.4, "duración");
    cerca(fuerza, 0.707, 0.05, "fuerza");
    cerca(frecuencia, 440, 6, "frecuencia");
    await contexto.close();
  },
  async "imagen y sonido, a trozos y con una pausa"() {
    const contexto = new AudioContext(), salida = contexto.createMediaStreamDestination();
    await contexto.resume();
    tono(contexto, 880).connect(salida);
    const dibujo = lienzo(), pincel = dibujo.getContext("2d");
    const flujo = new MediaStream([...dibujo.captureStream().getTracks(), ...salida.stream.getTracks()]);
    const pinta = (de) => () => { pincel.fillStyle = de; pincel.fillRect(0, 0, 320, 240); };
    // La primera imagen es lo que ya hay en el lienzo.
    pinta("rgb(220, 30, 30)")();
    const { avisos, trozos, todo } = await grabar(flujo, {}, async (grabador) => {
      await dibujar(1400, pinta("rgb(220, 30, 30)"));
      grabador.pause();
      igual(grabador.state, "paused");
      await dibujar(1500, pinta("rgb(30, 200, 30)"));
      grabador.resume();
      igual(grabador.state, "recording");
      await dibujar(1400, pinta("rgb(30, 60, 220)"));
    }, 300);
    igual([avisos[0], avisos.filter((que) => que !== "dataavailable"), avisos.slice(-2)],
      ["start", ["start", "pause", "resume", "stop"], ["dataavailable", "stop"]]);
    if (trozos.length < 3) throw new Error(`solo ha llegado en ${trozos.length} trozos`);
    igual(todo.type, "video/mp4;codecs=avc1.4d0028,mp4a.40.2");
    // Un archivo entregado mientras se graba no dice cuánto dura hasta llegar al final.
    const video = await abrir(todo);
    igual([video.duration, video.ended], [Infinity, false]);
    color(punto(video, 200, 150), [220, 30, 30], "antes de la pausa");
    const final = evento(video, "ended");
    await video.play();
    await final;
    igual([video.ended, video.paused], [true, true]);
    cerca(video.duration, 2.8, 0.5, "duración al acabar");
    color(punto(video, 200, 150), [30, 60, 220], "después de la pausa");
    video.remove();
    const { dura, fuerza, frecuencia } = await oir(todo);
    cerca(dura, 2.8, 0.5, "duración sin la pausa");
    cerca(fuerza, 0.707, 0.08, "fuerza");
    cerca(frecuencia, 880, 15, "frecuencia");
    await contexto.close();
  },
  async "se para al acabar las pistas y al cambiarlas"() {
    const flujo = lienzo().captureStream();
    const primera = await grabar(flujo, {}, (grabador) => {
      igual(como(() => grabador.start()), "InvalidStateError");
      flujo.getTracks()[0].stop();
      return evento(grabador, "stop");
    });
    igual(primera.avisos, ["start", "dataavailable", "stop"]);
    const otro = lienzo().captureStream();
    const segunda = await grabar(otro, {}, (grabador) => {
      otro.addTrack(lienzo().captureStream().getTracks()[0]);
      return evento(grabador, "stop");
    });
    igual(segunda.avisos, ["start", "error", "dataavailable", "stop"]);
  },
  async "una pista apagada graba negro y silencio"() {
    const contexto = new AudioContext(), salida = contexto.createMediaStreamDestination();
    await contexto.resume();
    tono(contexto, 440).connect(salida);
    const dibujo = lienzo(), pincel = dibujo.getContext("2d");
    const flujo = new MediaStream([...dibujo.captureStream().getTracks(), ...salida.stream.getTracks()]);
    for (const pista of flujo.getTracks()) pista.enabled = false;
    const { todo } = await grabar(flujo, {}, () => dibujar(900, () => {
      pincel.fillStyle = "white";
      pincel.fillRect(0, 0, 320, 240);
    }));
    const video = await abrir(todo);
    color(punto(video, 200, 150), [0, 0, 0], "apagada");
    video.remove();
    cerca((await oir(todo)).fuerza, 0, 0.001, "fuerza");
    await contexto.close();
  },
  async "nadie guarda el grabador"() {
    const trozos = [];
    const fin = new Promise((bien) => {
      const dibujo = lienzo();
      dibujo.getContext("2d").fillRect(0, 0, 10, 10);
      const grabador = new MediaRecorder(dibujo.captureStream());
      grabador.ondataavailable = (e) => trozos.push(e.data);
      grabador.onstop = bien;
      grabador.start();
      setTimeout(((flujo) => () => flujo.getTracks()[0].stop())(grabador.stream), 700);
    });
    for (let i = 0; i < 40; i++) { new Array(200000).fill(i).map((x) => ({ x })); await espera(10); }
    await Promise.race([fin, espera(6000).then(() => { throw new Error("no ha terminado"); })]);
    if (!(trozos.length === 1 && trozos[0].size > 500)) throw new Error("no ha entregado nada");
  },
  async "un lienzo con imágenes de otra web no se graba"() {
    const imagen = new Image();
    imagen.src = location.origin.replace("127.0.0.1", "localhost") + "/otra.svg";
    const llega = await Promise.race([evento(imagen, "load").then(() => true), evento(imagen, "error").then(() => false)]);
    if (!llega) throw new Error("no hay imagen con la que probar");
    const dibujo = lienzo();
    const flujo = dibujo.captureStream();
    dibujo.getContext("2d").drawImage(imagen, 0, 0);
    igual(como(() => dibujo.captureStream()), "SecurityError");
    const { todo } = await grabar(flujo, {}, () => dibujar(500, () => dibujo.getContext("2d").drawImage(imagen, 0, 0)));
    if (todo.size > 2000) throw new Error(`ha grabado ${todo.size} bytes`);
  },
  async "del sonido grabable a otro contexto"() {
    const uno = new AudioContext({ sampleRate: 48000 }), otro = new AudioContext({ sampleRate: 48000 });
    await Promise.all([uno.resume(), otro.resume()]);
    const salida = uno.createMediaStreamDestination();
    tono(uno, 440).connect(salida);
    const medidor = new AnalyserNode(otro, { fftSize: 2048 });
    otro.createMediaStreamSource(salida.stream).connect(medidor);
    const datos = new Float32Array(2048);
    let mayor = 0;
    for (let i = 0; i < 40 && mayor < 0.9; i++) {
      await espera(50);
      medidor.getFloatTimeDomainData(datos);
      mayor = Math.max(...datos);
    }
    cerca(mayor, 1, 0.1, "lo que llega");
    await Promise.all([uno.close(), otro.close()]);
  },
};
