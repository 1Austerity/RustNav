//! Escribir en una zona editable y en un campo: mover el cursor, borrar, copiar y pegar, deshacer y
//! rehacer, con las teclas de siempre, y lo que la página se entera de todo eso.
//!
//! `cargo test --release --features pruebas --test editores`

#![cfg(windows)]

mod comun;

use std::sync::{Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use comun::Navegador;
use comun::ventana::{
    ABAJO, ARRIBA, CONTROL, DERECHA, F9, FIN, INICIO, INTRO, IZQUIERDA, MAYUSCULAS, RETROCESO,
    SUPRIMIR, Ventana, atajo, escribir, esperar_calma, tecla, ventana,
};

/// Al pulsar F9 cuenta cómo ha quedado lo editado, con el cursor (`*`) o los extremos de lo elegido
/// (`~` y `*`), y las ediciones avisadas desde la vez anterior.
const COMUN: &str = r#"<!doctype html><meta charset="utf-8"><style>
body { font: 20px monospace; margin: 20px; width: 700px }
#e { outline: none } #e p { margin: 0 }
</style>
CUERPO
<script>
let avisos = [];
const apuntar = (e) => avisos.push((e.type == "input" ? "" : e.type == "change" ? "change" : "?") +
  (e.inputType ?? "") + (e.data == null ? "" : "=" + e.data) +
  (e.type == "beforeinput" && e.dataTransfer ? "+" + e.dataTransfer.getData("text/plain") : ""));
for (const tipo of ["beforeinput", "input", "change"]) addEventListener(tipo, apuntar, true);
const marcar = (nodo, a, f) => {
  let salida = "";
  const poner = (n, i) => {
    if (f.node == n && f.offset == i) salida += "*";
    else if (a.node == n && a.offset == i) salida += "~";
  };
  const recorrer = (n) => {
    if (n.nodeType == 3) {
      for (let i = 0; i <= n.length; i++) { poner(n, i); salida += n.data[i] ?? ""; }
      return;
    }
    n.childNodes.forEach((hijo, i) => {
      poner(n, i);
      const nombre = hijo.nodeName.toLowerCase();
      if (hijo.nodeType == 1) salida += `(${nombre})`;
      recorrer(hijo);
      if (hijo.nodeType == 1 && nombre != "br" && nombre != "img") salida += `(/${nombre})`;
    });
    poner(n, n.childNodes.length);
  };
  recorrer(nodo);
  return salida;
};
const estado = () => {
  const activo = document.activeElement;
  if (activo.value !== undefined) {
    const { value: v, selectionStart: i, selectionEnd: f } = activo;
    return i == f ? v.slice(0, i) + "*" + v.slice(i) : v.slice(0, i) + "~" + v.slice(i, f) + "*" + v.slice(f);
  }
  const s = getSelection();
  return marcar(document.getElementById("e"), { node: s.anchorNode, offset: s.anchorOffset },
    { node: s.focusNode, offset: s.focusOffset });
};
let contadas = 0;
addEventListener("keydown", (e) => {
  if (e.key != "F9") return;
  e.preventDefault();
  const dicho = [++contadas, estado().replaceAll("\n", "/"), avisos.join(",")].join("\t");
  avisos = [];
  fetch("/estado/" + [...new TextEncoder().encode(dicho)].map((b) => b.toString(16).padStart(2, "0")).join(""));
}, true);
onload = () => { INICIO; fetch("/lista"); };
</script>"#;

const RICO: &str = r#"<div id="e" contenteditable><p>uno dos tres</p><p>cuatro</p><p><br></p><p>fin</p></div>"#;
const VACIO: &str = r#"<div id="e" contenteditable></div>"#;
const CAMPOS: &str = r#"<input id="c" value="uno dos tres"><textarea id="t">uno
dos tres</textarea>"#;
const LARGO: &str = r#"<textarea id="l" style="font: 20px monospace; width: 10ch; height: 9em;
padding: 0; overflow: hidden">uno dos tres cuatro

cinco seis siete
</textarea>"#;

fn responder(ruta: &str, _: u16, _: usize) -> (&'static str, String) {
    let (cuerpo, inicio) = match ruta {
        "/rico" => (RICO, "e.focus(); getSelection().collapse(e.firstChild.firstChild, 0)"),
        "/vacio" => (VACIO, "e.focus()"),
        "/largo" => (LARGO, "l.focus(); l.setSelectionRange(3, 3)"),
        "/campos" => (CAMPOS, "c.focus(); c.setSelectionRange(0, 0)"),
        _ => return ("text/plain", String::new()),
    };
    ("text/html", COMUN.replace("CUERPO", cuerpo).replace("INICIO", inicio))
}

/// Al cambiar de ventana, Windows olvida las teclas que estaban sujetas: de una en una.
static TURNO: Mutex<()> = Mutex::new(());

struct Editor {
    navegador: Navegador,
    hoja: Ventana,
    contadas: usize,
    fallos: Vec<String>,
    _turno: MutexGuard<'static, ()>,
}

impl Editor {
    fn abrir(nombre: &str, ruta: &str) -> Self {
        let turno = TURNO.lock().unwrap_or_else(PoisonError::into_inner);
        let copiado = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("copiado-editores.txt");
        let entorno = [("RUSTNAV_PORTAPAPELES", copiado.to_str().unwrap())];
        let mut navegador = Navegador::abrir_con(nombre, &[ruta], responder, &entorno);
        navegador.esperar("/lista", 1);
        let hoja = ventana(navegador.id());
        esperar_calma(hoja);
        Self { navegador, hoja, contadas: 0, fallos: Vec::new(), _turno: turno }
    }

    /// Lo que cuenta la página: lo editado y los avisos.
    fn estado(&mut self) -> (String, String) {
        tecla(self.hoja, F9);
        self.contadas += 1;
        let inicio = Instant::now();
        loop {
            self.navegador.comprobar_abierto();
            let vistos: Vec<String> = (self.navegador.servidor.resumen().iter())
                .filter_map(|ruta| ruta.strip_prefix("/estado/").map(descifrar))
                .collect();
            for visto in &vistos {
                let mut partes = visto.split('\t').map(str::to_owned);
                if partes.next() == Some(self.contadas.to_string()) {
                    return (partes.next().unwrap(), partes.next().unwrap());
                }
            }
            assert!(inicio.elapsed() < Duration::from_secs(20), "la página no contesta: {vistos:?}");
            thread::sleep(Duration::from_millis(30));
        }
    }

    fn comparar(&mut self, que: &str, visto: &str, esperado: &str) {
        if visto != esperado {
            self.fallos.push(format!("{que}:\n    sale     {visto}\n    esperado {esperado}"));
        }
    }

    fn queda(&mut self, que: &str, esperado: &str) {
        let (estado, _) = self.estado();
        self.comparar(que, &estado, esperado);
    }

    fn queda_y_avisa(&mut self, que: &str, esperado: &str, avisos: &str) {
        let (estado, vistos) = self.estado();
        self.comparar(que, &estado, esperado);
        self.comparar(&format!("{que}, avisos"), &vistos, avisos);
    }

    fn cerrar(self) {
        self.navegador.cerrar();
        assert!(self.fallos.is_empty(), "\n{}", self.fallos.join("\n"));
    }
}

fn descifrar(cifrado: &str) -> String {
    let bytes = (0..cifrado.len()).step_by(2).map(|i| u8::from_str_radix(&cifrado[i..i + 2], 16).unwrap());
    String::from_utf8(bytes.collect()).unwrap()
}

const RESTO: &str = "(p)cuatro(/p)(p)(br)(/p)(p)fin(/p)";

#[test]
fn zona_editable() {
    let mut e = Editor::abrir("rico", "/rico");
    let hoja = e.hoja;

    // Mover el cursor.
    tecla(hoja, FIN);
    e.queda("Fin", &format!("(p)uno dos tres*(/p){RESTO}"));
    atajo(hoja, &[CONTROL], IZQUIERDA);
    e.queda("Ctrl+izquierda", &format!("(p)uno dos *tres(/p){RESTO}"));
    tecla(hoja, ABAJO);
    e.queda("abajo, a una línea más corta", "(p)uno dos tres(/p)(p)cuatro*(/p)(p)(br)(/p)(p)fin(/p)");
    tecla(hoja, ABAJO);
    e.queda("abajo, a una línea vacía", "(p)uno dos tres(/p)(p)cuatro(/p)(p)*(br)(/p)(p)fin(/p)");
    tecla(hoja, ABAJO);
    e.queda("abajo otra vez", "(p)uno dos tres(/p)(p)cuatro(/p)(p)(br)(/p)(p)fin*(/p)");
    for _ in 0..3 {
        tecla(hoja, ARRIBA);
    }
    e.queda("arriba, a la misma columna", &format!("(p)uno dos *tres(/p){RESTO}"));
    atajo(hoja, &[CONTROL], FIN);
    e.queda("Ctrl+Fin", "(p)uno dos tres(/p)(p)cuatro(/p)(p)(br)(/p)(p)fin*(/p)");
    atajo(hoja, &[CONTROL], INICIO);
    e.queda("Ctrl+Inicio", &format!("(p)*uno dos tres(/p){RESTO}"));
    atajo(hoja, &[CONTROL], DERECHA);
    atajo(hoja, &[MAYUSCULAS], DERECHA);
    atajo(hoja, &[MAYUSCULAS], DERECHA);
    e.queda("Mayús+derecha", &format!("(p)uno ~do*s tres(/p){RESTO}"));
    tecla(hoja, DERECHA);
    e.queda_y_avisa("derecha deja lo elegido", &format!("(p)uno do*s tres(/p){RESTO}"), "");

    // Escribir, deshacer y rehacer.
    escribir(hoja, "ab");
    e.queda_y_avisa(
        "escribir",
        &format!("(p)uno doab*s tres(/p){RESTO}"),
        "?insertText=a,insertText=a,?insertText=b,insertText=b",
    );
    atajo(hoja, &[CONTROL], u32::from(b'Z'));
    e.queda_y_avisa("Ctrl+Z", &format!("(p)uno do*s tres(/p){RESTO}"), "?historyUndo,historyUndo");
    atajo(hoja, &[CONTROL], u32::from(b'Y'));
    e.queda_y_avisa("Ctrl+Y", &format!("(p)uno doab*s tres(/p){RESTO}"), "?historyRedo,historyRedo");
    atajo(hoja, &[CONTROL], RETROCESO);
    e.queda_y_avisa(
        "Ctrl+Retroceso",
        &format!("(p)uno *s tres(/p){RESTO}"),
        "?deleteWordBackward,deleteWordBackward",
    );
    atajo(hoja, &[CONTROL], u32::from(b'Z'));
    atajo(hoja, &[CONTROL], u32::from(b'Z'));
    e.queda("deshacer dos pasos", &format!("(p)uno do*s tres(/p){RESTO}"));

    // Partir un párrafo y volver a unirlo.
    tecla(hoja, INTRO);
    e.queda("Intro", &format!("(p)uno do(/p)(p)*s tres(/p){RESTO}"));
    atajo(hoja, &[CONTROL], u32::from(b'Z'));
    e.queda("deshacer Intro", &format!("(p)uno do*s tres(/p){RESTO}"));

    // Cortar y pegar. El portapapeles de la prueba siempre da «secreto».
    atajo(hoja, &[CONTROL, MAYUSCULAS], IZQUIERDA);
    e.estado();
    atajo(hoja, &[CONTROL], u32::from(b'X'));
    e.queda_y_avisa(
        "cortar",
        &format!("(p)uno *s tres(/p){RESTO}"),
        "?deleteByCut,deleteByCut",
    );
    atajo(hoja, &[CONTROL], u32::from(b'V'));
    e.queda_y_avisa(
        "pegar",
        &format!("(p)uno secreto*s tres(/p){RESTO}"),
        "?insertFromPaste+secreto,insertFromPaste",
    );
    atajo(hoja, &[CONTROL], u32::from(b'Z'));
    atajo(hoja, &[CONTROL], u32::from(b'Z'));
    e.queda("deshacer pegar y cortar", &format!("(p)uno *do~s tres(/p){RESTO}"));

    // Elegirlo todo se queda dentro de la zona editable.
    atajo(hoja, &[CONTROL], u32::from(b'A'));
    escribir(hoja, "x");
    let (estado, _) = e.estado();
    assert!(estado.contains("x*") && !estado.contains("fin"), "elegir todo y escribir: {estado}");
    atajo(hoja, &[CONTROL], u32::from(b'Z'));
    let (estado, _) = e.estado();
    let limpio: String = estado.chars().filter(|c| !"*~".contains(*c)).collect();
    e.comparar("deshacer haberlo borrado todo", &limpio, &format!("(p)uno dos tres(/p){RESTO}"));
    e.cerrar();
}

#[test]
fn zona_editable_vacia() {
    let mut e = Editor::abrir("vacio", "/vacio");
    let hoja = e.hoja;
    escribir(hoja, "hola");
    e.queda("escribir en vacío", "hola*");
    tecla(hoja, IZQUIERDA);
    tecla(hoja, SUPRIMIR);
    e.queda("suprimir", "hol*");
    atajo(hoja, &[CONTROL], u32::from(b'Z'));
    atajo(hoja, &[CONTROL], u32::from(b'Z'));
    e.queda("deshacerlo todo", "*");
    atajo(hoja, &[CONTROL, MAYUSCULAS], u32::from(b'Z'));
    e.queda("Ctrl+Mayús+Z", "hola*");
    e.cerrar();
}

#[test]
fn campos() {
    let mut e = Editor::abrir("campos", "/campos");
    let hoja = e.hoja;
    tecla(hoja, FIN);
    escribir(hoja, "xy");
    e.queda("escribir", "uno dos tresxy*");
    atajo(hoja, &[CONTROL], u32::from(b'Z'));
    e.queda("Ctrl+Z", "uno dos tres*");
    atajo(hoja, &[CONTROL], u32::from(b'Y'));
    e.queda("Ctrl+Y", "uno dos tresxy*");
    atajo(hoja, &[CONTROL], RETROCESO);
    e.estado();
    atajo(hoja, &[CONTROL], INICIO);
    atajo(hoja, &[CONTROL], SUPRIMIR);
    e.queda_y_avisa("Ctrl+Suprimir", "*dos ", "?deleteWordForward,deleteWordForward");
    atajo(hoja, &[CONTROL], u32::from(b'V'));
    e.queda_y_avisa("pegar", "secreto*dos ", "?insertFromPaste=secreto,insertFromPaste=secreto");
    tecla(hoja, 0x09);
    e.queda_y_avisa("al salir avisa una vez del cambio", "*uno/dos tres", "change");
    tecla(hoja, ABAJO);
    atajo(hoja, &[MAYUSCULAS], FIN);
    tecla(hoja, SUPRIMIR);
    e.queda("borrar una línea", "uno/*");
    atajo(hoja, &[CONTROL], u32::from(b'Z'));
    e.queda("deshacer en varias líneas", "uno/~dos tres*");
    e.cerrar();
}

/// Las líneas que hace el campo para que el texto quepa cuentan como las escritas.
#[test]
fn lineas_de_un_campo() {
    let mut e = Editor::abrir("lineas", "/largo");
    let hoja = e.hoja;
    let bajadas = [
        "uno dos tre*s cuatro//cinco seis siete/",
        "uno dos tres cua*tro//cinco seis siete/",
        "uno dos tres cuatro/*/cinco seis siete/",
        "uno dos tres cuatro//cin*co seis siete/",
        "uno dos tres cuatro//cinco seis sie*te/",
        "uno dos tres cuatro//cinco seis siete/*",
    ];
    for (vez, esperado) in bajadas.iter().enumerate() {
        tecla(hoja, ABAJO);
        e.queda(&format!("bajar {}", vez + 1), esperado);
    }
    for (vez, esperado) in bajadas.iter().rev().skip(1).take(5).enumerate() {
        tecla(hoja, ARRIBA);
        e.queda(&format!("subir {}", vez + 1), esperado);
    }
    tecla(hoja, FIN);
    e.queda("Fin", "uno dos tres* cuatro//cinco seis siete/");
    tecla(hoja, INICIO);
    e.queda("Inicio", "uno dos *tres cuatro//cinco seis siete/");
    atajo(hoja, &[MAYUSCULAS], ABAJO);
    e.queda("elegir una línea", "uno dos ~tres *cuatro//cinco seis siete/");
    tecla(hoja, ARRIBA);
    e.queda("dejar lo elegido", "*uno dos tres cuatro//cinco seis siete/");
    e.cerrar();
}
