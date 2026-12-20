const pulsacion = () => new Promise((bien) => addEventListener("click", bien, { once: true, capture: true }));
const texto = (valor, tipo = "text/plain") => new ClipboardItem({ [tipo]: valor });

async function niega(hacer) {
  let error = null;
  try { await hacer(); } catch (e) { error = e; }
  igual(error && error.name, "NotAllowedError");
}

const casos = {
  async "sin pulsacion no se copia"() {
    igual(navigator.userActivation.isActive, false);
    await niega(() => navigator.clipboard.writeText("robado"));
    await niega(() => navigator.clipboard.write([texto("robado")]));
  },
  async "writeText tras pulsar"() {
    document.body.style.height = "500px";
    await pulsacion();
    await navigator.clipboard.writeText("uno ñ");
  },
  async "write con texto y con Blob"() {
    await pulsacion();
    await navigator.clipboard.write([texto("dos")]);
    await navigator.clipboard.write([new ClipboardItem({
      "text/html": new Blob(["<b>tres</b>"], { type: "text/html" }),
      "text/plain": Promise.resolve(new Blob(["tres"], { type: "text/plain" })),
    })]);
  },
  async "write sin texto se rechaza"() {
    await pulsacion();
    await niega(() => navigator.clipboard.write([texto(new Blob(["x"]), "image/png")]));
    await niega(() => navigator.clipboard.write([texto(Promise.reject(new Error("no")))]));
    await niega(() => navigator.clipboard.write([]));
  },
  async "leer se niega aun tras pulsar"() {
    await pulsacion();
    await niega(() => navigator.clipboard.readText());
  },
};
