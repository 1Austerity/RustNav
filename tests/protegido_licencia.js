// Casos de protegido.rs con una licencia de verdad.
async function licencia(mensaje) {
  const xml = new DOMParser().parseFromString(new TextDecoder("utf-16le").decode(mensaje), "application/xml");
  const cabeceras = {};
  for (const una of xml.querySelectorAll("HttpHeader")) {
    cabeceras[una.querySelector("name").textContent] = una.querySelector("value").textContent;
  }
  const texto = new TextDecoder("utf-16le").decode(await datosDeInicio().then((d) => d.slice(d.length % 2)));
  const respuesta = await fetch(/<LA_URL>(.*?)<\/LA_URL>/.exec(texto)[1], {
    method: "POST",
    headers: cabeceras,
    body: atob(xml.querySelector("Challenge").textContent),
  });
  igual(respuesta.status, 200);
  return respuesta.arrayBuffer();
}

/// Para que un fallo diga en qué paso ha sido.
const en = (paso, promesa) => promesa.catch((error) => { throw Error(`${paso}: ${error.name} ${error.message}`); });

async function suena(antes, tipo = AAC, elemento = "audio", ruta = "/sonido") {
  const capacidades = [{ contentType: tipo, robustness: "2000" }];
  const concedido = await navigator.requestMediaKeySystemAccess(SISTEMA, pedido(
    tipo === AAC ? {} : { audioCapabilities: [], videoCapabilities: capacidades }));
  const claves = await en("claves", concedido.createMediaKeys());
  const audio = document.createElement(elemento);
  document.body.append(audio);
  audio.muted = true;
  if (antes) await en("poner claves", audio.setMediaKeys(claves));
  let sesion;
  const estados = new Promise((listo, mal) => {
    audio.onencrypted = async (aviso) => {
      try {
        if (sesion) return;
        sesion = claves.createSession();
        if (!antes) await audio.setMediaKeys(claves);
        // Primero puede estar «status-pending».
        sesion.onkeystatuseschange = () => {
          const lista = [...sesion.keyStatuses];
          if (lista[0]?.[1] !== "status-pending") listo(lista);
        };
        sesion.onmessage = async (e) => sesion.update(await licencia(e.message)).catch(mal);
        await sesion.generateRequest(aviso.initDataType, aviso.initData);
      } catch (error) { mal(error); }
    };
  });
  const medios = new MediaSource();
  audio.src = URL.createObjectURL(medios);
  await suceso(medios, "sourceopen");
  const trozos = medios.addSourceBuffer(tipo);
  const guardado = suceso(trozos, "updateend");
  trozos.appendBuffer(await sonido(ruta));
  const [[clave, estado]] = await estados;
  igual([...new Uint8Array(clave)], Array.from({ length: 16 }, (_, n) => n + 1));
  igual([estado, sesion.keyStatuses.has(clave), sesion.keyStatuses.get(clave)], ["usable", true, "usable"]);
  await guardado;
  medios.endOfStream();
  const fin = suceso(audio, "ended");
  const roto = suceso(audio, "error").then(() => { throw Error(`error ${audio.error.code} de reproducción`); });
  await en("play", Promise.race([audio.play(), roto]));
  await Promise.race([fin, roto]);
  igual([audio.error, audio.currentTime > 1.9], [null, true]);
  if (elemento === "video") {
    igual([audio.videoWidth, audio.videoHeight], [320, 240]);
    // La página no puede copiar la imagen: solo ve el color de su hueco.
    const lienzo = new OffscreenCanvas(320, 240).getContext("2d");
    lienzo.drawImage(audio, 0, 0);
    igual([...lienzo.getImageData(160, 120, 1, 1).data], [3, 1, 4, 255]);
  }
  audio.remove();
  await sesion.close();
  igual(sesion.keyStatuses.size, 0);
}

const casos = {
  "suena con las claves puestas antes": () => suena(true),
  "suena con las claves puestas al saber que está cifrado": () => suena(false),
  "un vídeo llega al final sin dejarse copiar": () => suena(true, H264, "video", "/video"),
};
