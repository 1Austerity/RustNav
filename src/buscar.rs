//! «Buscar en la página»: se resalta con JavaScript dentro del documento.

const GUION: &str = r##"(function (consulta, paso) {
  var estado = window.__rustnavBuscar;
  function limpiar() {
    if (!estado) return;
    estado.marcas.forEach(function (m) {
      var padre = m.parentNode;
      if (!padre) return;
      padre.replaceChild(document.createTextNode(m.textContent), m);
      padre.normalize();
    });
    estado = window.__rustnavBuscar = null;
  }
  if (!consulta) { limpiar(); return "0/0"; }
  if (!estado || estado.consulta !== consulta) {
    limpiar();
    estado = window.__rustnavBuscar = { consulta: consulta, marcas: [], actual: 0 };
    var aguja = consulta.toLowerCase();
    var nodos = [];
    var recorrido = document.createTreeWalker(document.body || document.documentElement, 4);
    var nodo;
    while ((nodo = recorrido.nextNode())) {
      var padre = nodo.parentElement;
      if (!padre || /^(SCRIPT|STYLE|NOSCRIPT|TEXTAREA|OPTION)$/.test(padre.tagName)) continue;
      if (padre.getClientRects().length === 0) continue;
      if (nodo.nodeValue.toLowerCase().indexOf(aguja) !== -1) nodos.push(nodo);
    }
    for (var i = 0; i < nodos.length && estado.marcas.length < 1000; i++) {
      var texto = nodos[i];
      var pos;
      while (texto && (pos = texto.nodeValue.toLowerCase().indexOf(aguja)) !== -1) {
        var hallado = texto.splitText(pos);
        var resto = hallado.splitText(consulta.length);
        var marca = document.createElement("mark");
        marca.style.cssText = "background:#ffe066;color:#111;padding:0;";
        hallado.parentNode.replaceChild(marca, hallado);
        marca.appendChild(hallado);
        estado.marcas.push(marca);
        texto = resto;
      }
    }
  } else if (estado.marcas.length) {
    estado.actual = (estado.actual + paso + estado.marcas.length) % estado.marcas.length;
  }
  estado.marcas.forEach(function (m, i) {
    m.style.background = i === estado.actual ? "#ff9632" : "#ffe066";
  });
  var actual = estado.marcas[estado.actual];
  if (actual) actual.scrollIntoView({ block: "center", inline: "nearest" });
  return (estado.marcas.length ? estado.actual + 1 : 0) + "/" + estado.marcas.length;
})"##;

/// `paso`: 1 avanza, -1 retrocede.
pub fn guion(consulta: &str, paso: i32) -> String {
    let consulta = serde_json::to_string(consulta).unwrap_or_else(|_| "\"\"".into());
    format!("{GUION}({consulta}, {paso})")
}
