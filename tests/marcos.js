// La marca la pone un script del navegador, como `compat.js`, que debe ejecutarse en cada documento.
const cargado = (f) => new Promise((listo) => f.addEventListener("load", listo, { once: true }));

async function nuevo(propiedades = {}) {
  const f = Object.assign(document.createElement("iframe"), propiedades);
  const carga = cargado(f);
  document.body.append(f);
  await carga;
  return f;
}

const dice = (f) => new Promise((listo) => {
  addEventListener("message", (e) => e.source === f.contentWindow && listo(e.data));
  document.body.append(f);
});

const casos = {
  "en la propia página": () => igual(self.marca, "puesta"),
  "en lo que se escribe en un marco vacío": async () => {
    const f = document.createElement("iframe");
    document.body.append(f);
    igual(f.contentWindow.marca, undefined);
    f.contentDocument.open();
    f.contentDocument.write("<script>self.vista = self.marca<\/script>");
    f.contentDocument.close();
    igual(f.contentWindow.vista, "puesta");
  },
  "antes que los scripts de un marco del mismo origen": async () => {
    igual(await dice(Object.assign(document.createElement("iframe"), { src: "/marco" })), "puesta");
  },
  "antes que los scripts de un marco de otro origen": async () => {
    const src = `http://localhost:${location.port}/marco`;
    igual(await dice(Object.assign(document.createElement("iframe"), { src })), "puesta");
  },
  "en un marco con srcdoc": async () => {
    const srcdoc = "<script>parent.postMessage(self.marca, '*')<\/script>";
    igual(await dice(Object.assign(document.createElement("iframe"), { srcdoc })), "puesta");
  },
  "al navegar dentro del marco": async () => {
    const f = await nuevo({ src: "/marco" });
    const carga = cargado(f);
    f.contentWindow.location = "/marco?otra";
    await carga;
    igual(f.contentWindow.marca, "puesta");
  },
  "los atributos del marco se reflejan": async () => {
    const f = document.createElement("iframe");
    for (const [propiedad, atributo] of Object.entries({
      allow: "allow", align: "align", scrolling: "scrolling", marginWidth: "marginwidth", marginHeight: "marginheight",
    })) {
      igual(f[propiedad], "");
      f[propiedad] = "a b";
      igual([f.getAttribute(atributo), f[propiedad]], ["a b", "a b"]);
    }
    f.marginWidth = null;
    igual(f.marginWidth, "");
  },
};
