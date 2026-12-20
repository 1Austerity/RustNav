// Cada caso lanza una excepción si algo no es como debe; el resultado se cuenta por la red.
function igual(hay, debe) {
  const a = JSON.stringify(ArrayBuffer.isView(hay) ? Array.from(hay) : hay);
  const b = JSON.stringify(ArrayBuffer.isView(debe) ? Array.from(debe) : debe);
  if (a !== b) throw new Error(`hay ${a} y debe haber ${b}`);
}

async function rechaza(hacer) {
  let error = null;
  try { await hacer(); } catch (e) { error = e; }
  if (!error) throw new Error("se ha aceptado");
  if (!(error instanceof TypeError)) throw new Error(`da ${error.name} en vez de TypeError`);
}

function ruta(estado, n, motivo = "") {
  return (estado + Object.keys(casos)[n] + motivo).normalize("NFD").replaceAll(/[^!-~]|[?#%]/g, "_");
}

async function ejecutar(n) {
  let resultado = ruta("/bien/", n);
  try {
    await Object.values(casos)[n]();
  } catch (e) {
    resultado = ruta("/mal/", n, ` => ${e}`);
  }
  await fetch(resultado);
}
