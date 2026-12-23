// Qué permisos tiene cada marco. El servidor es el mismo para los dos orígenes, 127.0.0.1 y localhost.
const PROPIO = location.origin;
const AJENO = `http://localhost:${location.port}`;

/// Carga un marco y le pregunta qué puede usar. `antes` prepara el elemento.
async function marco(origen, atributos = {}, politica = "") {
  const f = document.createElement("iframe");
  for (const [nombre, valor] of Object.entries(atributos)) f.setAttribute(nombre, valor);
  f.src = `${origen}/marco${politica && `?politica=${politica}`}`;
  document.body.append(f);
  return pregunta(f);
}

function pregunta(f) {
  return new Promise((listo) => {
    addEventListener("message", function oye(e) {
      if (e.source !== f.contentWindow) return;
      removeEventListener("message", oye);
      listo(e.data);
    });
  });
}

const casos = {
  "la propia página puede usarlo todo": async () => {
    igual(await loQuePuede(), { avisos: "default", guardar: "prompt", mando: true, completa: true, pantalla: "prompt" });
  },
  "un marco del mismo origen, igual": async () => {
    igual(await marco(PROPIO), await loQuePuede());
  },
  "un marco ajeno solo puede usar el mando": async () => {
    igual(await marco(AJENO), { avisos: "denied", guardar: "denied", mando: true, completa: false, pantalla: "denied" });
  },
  "pedir avisos desde un marco ajeno no pregunta": async () => {
    igual((await marco(AJENO, { name: "pide" })).pedido, "denied");
  },
  "allow concede solo lo que nombra": async () => {
    const puede = await marco(AJENO, { allow: "fullscreen; screen-wake-lock *; notifications" });
    igual(puede, { avisos: "denied", guardar: "denied", mando: true, completa: true, pantalla: "prompt" });
  },
  "allow a otro origen no concede": async () => {
    igual((await marco(AJENO, { allow: "fullscreen https://otra.example 'self'" })).completa, false);
  },
  "allow puede quitar": async () => {
    const puede = await marco(PROPIO, { allow: "gamepad 'none'; fullscreen 'none'", allowfullscreen: "" });
    igual([puede.mando, puede.completa, puede.avisos], [false, false, "default"]);
  },
  "allowfullscreen concede la pantalla completa": async () => {
    igual((await marco(AJENO, { allowfullscreen: "" })).completa, true);
  },
  "un marco aislado con allow puede ponerse a pantalla completa": async () => {
    const puede = await marco(PROPIO, { allow: "fullscreen", sandbox: "allow-scripts" });
    igual([puede.completa, puede.avisos], [true, "denied"]);
  },
  "cambiar allow no afecta al documento ya cargado": async () => {
    const f = Object.assign(document.createElement("iframe"), { src: `${AJENO}/marco` });
    document.body.append(f);
    igual((await pregunta(f)).completa, false);
    f.allow = "fullscreen";
    f.contentWindow.postMessage("otra vez", "*");
    igual((await pregunta(f)).completa, false);
    f.src = `${AJENO}/marco?otra`;
    igual((await pregunta(f)).completa, true);
  },
  "la cabecera quita a la propia página": async () => {
    const puede = await marco(PROPIO, {}, "gamepad=(),%20fullscreen=();report-to=x,%20screen-wake-lock=(self)");
    igual([puede.mando, puede.completa, puede.pantalla], [false, false, "prompt"]);
  },
  "una cabecera mal escrita no cuenta": async () => {
    igual((await marco(PROPIO, {}, "gamepad=(),%20fullscreen=(")).mando, true);
  },
  "la cabecera manda sobre allow": async () => {
    igual((await marco(PROPIO, { name: "contiene" }, "fullscreen=(self)")).dentro.completa, false);
    const lista = `fullscreen=(self%20%22${AJENO}%22)`;
    igual((await marco(PROPIO, { name: "contiene" }, lista)).dentro.completa, true);
  },
  "un marco propio dentro de uno ajeno no recupera los permisos": async () => {
    const { dentro } = await marco(AJENO, { name: "contiene" });
    igual([dentro.avisos, dentro.completa], ["denied", false]);
  },
};
