// Casos de directo.rs.
async function fuente(duracion) {
  const video = document.createElement("video");
  const medios = new MediaSource();
  video.src = URL.createObjectURL(medios);
  await new Promise(listo => { medios.onsourceopen = listo; });
  if (duracion !== undefined) medios.duration = duracion;
  return { video, medios };
}

function tramos(rangos) {
  return Array.from({ length: rangos.length }, (_, n) => [rangos.start(n), rangos.end(n)]);
}

const casos = {
  async "sin duración no se puede saltar"() {
    const { video, medios } = await fuente();
    igual(Number.isNaN(medios.duration), true);
    igual(tramos(video.seekable), []);
  },
  async "con duración, de cero al final"() {
    const { video } = await fuente(12.5);
    igual(tramos(video.seekable), [[0, 12.5]]);
  },
  async "directo sin nada descargado"() {
    const { video, medios } = await fuente(Infinity);
    igual(medios.duration === Infinity, true);
    igual(tramos(video.seekable), []);
    igual(tramos(video.buffered), []);
  },
  async "directo con su tramo"() {
    const { video, medios } = await fuente(Infinity);
    medios.setLiveSeekableRange(1, 2);
    igual(tramos(video.seekable), [[1, 2]]);
    medios.setLiveSeekableRange(40, 42);
    igual(tramos(video.seekable), [[40, 42]]);
    medios.clearLiveSeekableRange();
    igual(tramos(video.seekable), []);
  },
  async "tramo enorme, como el de algunos reproductores"() {
    const { video, medios } = await fuente(Infinity);
    for (const hasta of [2 ** 32, Number.MAX_SAFE_INTEGER, Number.MAX_VALUE]) {
      medios.setLiveSeekableRange(0, hasta);
      igual(tramos(video.seekable), [[0, hasta]]);
    }
    video.currentTime = 1e9;
    igual(Number.isFinite(video.currentTime), true);
  },
  async "el tramo no cuenta si la duración es finita"() {
    const { video, medios } = await fuente(10);
    medios.setLiveSeekableRange(40, 42);
    igual(tramos(video.seekable), [[0, 10]]);
  },
  async "tramos no válidos"() {
    const { medios } = await fuente(Infinity);
    await rechaza(() => medios.setLiveSeekableRange(-1, 1));
    await rechaza(() => medios.setLiveSeekableRange(2, 1));
    await rechaza(() => medios.setLiveSeekableRange(0, Infinity));
    await rechaza(() => medios.setLiveSeekableRange(NaN, 1));
  },
  async "fuera de rango da IndexSizeError"() {
    const { video } = await fuente(Infinity);
    let error = "";
    try { video.seekable.end(0); } catch (e) { error = e.name; }
    igual(error, "IndexSizeError");
  },
  async "al quitar la fuente no queda tramo"() {
    const { video, medios } = await fuente(Infinity);
    medios.setLiveSeekableRange(1, 2);
    video.removeAttribute("src");
    video.load();
    igual(tramos(video.seekable), []);
  },
};
