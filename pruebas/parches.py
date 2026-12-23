"""Compara `vendor` con las librerías originales y escribe el inventario en vendor/PARCHES.md.

python pruebas/parches.py            rehace el inventario
python pruebas/parches.py CRATE      enseña las diferencias de una librería
python pruebas/parches.py --comprobar  falla si el inventario no está al día o falta una explicación

Las originales se buscan en la caché de Cargo, y si no están se bajan de crates.io. Cada cambio se explica en el código con un comentario
«Cambio local de Oxido»; los archivos que no lo tienen salen señalados."""
import difflib, glob, hashlib, io, json, os, re, sys, tarfile, tempfile, urllib.request
from concurrent.futures import ThreadPoolExecutor

RAIZ = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
CACHE = glob.glob(os.path.expanduser("~/.cargo/registry/src/*"))
# Lo que Cargo añade o quita al empaquetar; no son cambios.
AJENOS = {"Cargo.lock", "Cargo.toml.orig", ".cargo-ok", ".cargo_vcs_info.json"}
# En estos, un comentario llegaría a la página o se tomaría por un dato.
SIN_COMENTARIOS = {
    "servo-default-resources": "Páginas de error en español y con el aspecto del navegador",
    "stylo_atoms": "Nombres que usan las condiciones de `@media`",
}
MARCA = re.compile(r"Cambio local de [OÓ]xido[:.,]?\s*(.*)")


def archivos(carpeta):
    lista = {}
    for base, _, nombres in os.walk(carpeta):
        for nombre in nombres:
            ruta = os.path.join(base, nombre)
            corta = os.path.relpath(ruta, carpeta).replace("\\", "/")
            if nombre not in AJENOS and not corta.startswith(("target/", "bottles/")):
                lista[corta] = ruta
    return lista


def lineas(ruta):
    if not ruta:
        return []
    with open(ruta, "rb") as f:
        return f.read().decode("utf8", "replace").replace("\r\n", "\n").split("\n")


def motivo(nuevas):
    """La primera explicación del archivo, hasta el primer punto."""
    for i, linea in enumerate(nuevas):
        if hallada := MARCA.search(linea):
            texto = hallada[1]
            for otra in nuevas[i + 1 : i + 6]:
                sigue = re.match(r"\s*(?://[/!]?|#|\*|;)\s?(.*)", otra)
                if ". " in texto + " " or not sigue or not sigue[1]:
                    break
                texto += " " + sigue[1].strip()
            texto = re.sub(r"\s*(\*/|-->|#\}).*", "", texto).split(". ")[0].strip().rstrip(".")
            if texto:
                return texto[:1].upper() + texto[1:]
            sigue = (m[1] for l in nuevas[i + 1 :] if (m := re.match(r"\s*//[/!]? (\w.*)", l)))
            return next(sigue, "Sin más detalle").split(". ")[0].rstrip(".")
    return ""


def bajar(crate, version):
    """El paquete original, comprobado con la suma que da el índice de crates.io."""
    agente = {"User-Agent": "parches.py"}
    trozos = f"{crate[:2]}/{crate[2:4]}/{crate}"
    indice = urllib.request.urlopen(urllib.request.Request(f"https://index.crates.io/{trozos}", headers=agente)).read()
    datos = next(d for l in indice.decode().splitlines() if (d := json.loads(l))["vers"] == version)
    direccion = f"https://static.crates.io/crates/{crate}/{crate}-{version}.crate"
    paquete = urllib.request.urlopen(urllib.request.Request(direccion, headers=agente)).read()
    if hashlib.sha256(paquete).hexdigest() != datos["cksum"]:
        sys.exit(f"{crate} {version}: el paquete no coincide con su suma")
    carpeta = tempfile.mkdtemp(prefix="parches-")
    with tarfile.open(fileobj=io.BytesIO(paquete)) as archivo:
        archivo.extractall(carpeta, filter="data")
    return f"{carpeta}/{crate}-{version}"


def modulos(cambios):
    """Si lo único que hay son declaraciones de módulos o lo que se usa de ellos, se dice cuáles."""
    nuevos = []
    for linea in cambios:
        if linea.startswith("@@") or not linea[1:].strip() or re.match(r"[+-]\s*(#\[|pub\b.*\buse )", linea):
            continue
        hallado = re.fullmatch(r"\+\s*(?:pub(?:\(\w+\))? )?mod (\w+);", linea)
        if not hallado:
            return ""
        nuevos.append(f"`{hallado[1]}`")
    return "Declara " + ", ".join(nuevos) if nuevos else ""


def comparar(crate):
    propia = os.path.join(RAIZ, "vendor", crate)
    version = re.search(r'^version = "(.*?)"', "\n".join(lineas(propia + "/Cargo.toml")), re.M)[1]
    original = next((c for r in CACHE if os.path.isdir(c := os.path.join(r, f"{crate}-{version}"))), None)
    original = original or bajar(crate, version)
    a, b = archivos(original), archivos(propia)
    for corta in sorted(a.keys() | b.keys()):
        antes, ahora = lineas(a.get(corta)), lineas(b.get(corta))
        if antes != ahora:
            yield version, corta, corta not in a, corta not in b, antes, ahora


def main():
    comprobar = sys.argv[1:] == ["--comprobar"]
    if len(sys.argv) > 1 and not comprobar:
        for _, corta, _, _, antes, ahora in comparar(sys.argv[1]):
            print(*difflib.unified_diff(antes, ahora, "original/" + corta, "vendor/" + corta, lineterm=""), sep="\n")
        return
    tablas, resumen, sin_motivo = [], [], 0
    crates = [c for c in sorted(os.listdir(RAIZ + "/vendor")) if os.path.isdir(f"{RAIZ}/vendor/{c}")]
    with ThreadPoolExecutor(8) as hilos:
        diferencias = list(hilos.map(lambda crate: list(comparar(crate)), crates))
    for crate, cambiados in zip(crates, diferencias):
        filas, mas, menos, version = [], 0, 0, ""
        for version, corta, nuevo, borrado, antes, ahora in cambiados:
            cambios = [l for l in difflib.unified_diff(antes, ahora, lineterm="", n=0)][2:]
            s, r = (sum(l.startswith(c) for l in cambios) for c in "+-")
            mas, menos = mas + s, menos + r
            texto = "Borrado" if borrado else motivo(ahora) or modulos(cambios) or SIN_COMENTARIOS.get(crate) or "**sin explicar**"
            sin_motivo += texto == "**sin explicar**"
            filas.append(f"| `{corta}`{' (nuevo)' if nuevo else ''} | +{s} −{r} | {texto.replace('|', '¦')} |")
        resumen.append(f"| [{crate}](#{crate}) | {version} | {len(filas)} | +{mas} −{menos} |")
        tablas += [f"\n## {crate}\n", "| Archivo | Líneas | Primer motivo |", "|---|---|---|", *filas]
    texto = [
        "# Cambios locales en librerías ajenas\n",
        "Generado con `python pruebas/parches.py`; no se edita a mano. Un archivo puede tener varios",
        "cambios: aquí sale el primero y los demás están en el código, con «Cambio local de Oxido».\n",
        f"Archivos sin explicar: {sin_motivo}.\n",
        "| Librería | Versión | Archivos | Líneas |", "|---|---|---|---|", *resumen, *tablas,
    ]
    texto = "\n".join(texto) + "\n"
    inventario = RAIZ + "/vendor/PARCHES.md"
    if comprobar:
        al_dia = "\n".join(lineas(inventario)) == texto
    else:
        al_dia = True
        with open(inventario, "w", encoding="utf8", newline="\n") as f:
            f.write(texto)
    print(len(resumen), "librerías;", sin_motivo, "archivos sin explicar" + ("" if al_dia else "; falta rehacer PARCHES.md"))
    return bool(sin_motivo) or not al_dia


sys.exit(main())
