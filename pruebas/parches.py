"""Compara `vendor` con las librerías originales y escribe el inventario en vendor/PARCHES.md.

python pruebas/parches.py            rehace el inventario
python pruebas/parches.py CRATE      enseña las diferencias de una librería

Las originales se buscan en la caché de Cargo. Cada cambio se explica en el código con un comentario
«Cambio local de Oxido»; los archivos que no lo tienen salen señalados."""
import difflib, glob, os, re, sys

RAIZ = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
CACHE = glob.glob(os.path.expanduser("~/.cargo/registry/src/*"))
# Lo que Cargo añade o quita al empaquetar; no son cambios.
AJENOS = {"Cargo.lock", "Cargo.toml.orig", ".cargo-ok", ".cargo_vcs_info.json"}
MARCA = re.compile(r"Cambio local de [OÓ]xido[:.,]?\s*(.*)")


def archivos(carpeta):
    lista = {}
    for base, _, nombres in os.walk(carpeta):
        for nombre in nombres:
            ruta = os.path.join(base, nombre)
            corta = os.path.relpath(ruta, carpeta).replace("\\", "/")
            if nombre not in AJENOS and not corta.startswith("target/"):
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


def comparar(crate):
    propia = os.path.join(RAIZ, "vendor", crate)
    version = re.search(r'^version = "(.*?)"', "\n".join(lineas(propia + "/Cargo.toml")), re.M)[1]
    original = next((c for r in CACHE if os.path.isdir(c := os.path.join(r, f"{crate}-{version}"))), None)
    if not original:
        sys.exit(f"Falta {crate} {version} en la caché de Cargo: `cargo fetch` sin [patch.crates-io] la descarga")
    a, b = archivos(original), archivos(propia)
    for corta in sorted(a.keys() | b.keys()):
        antes, ahora = lineas(a.get(corta)), lineas(b.get(corta))
        if antes != ahora:
            yield version, corta, corta not in a, corta not in b, antes, ahora


def main():
    if len(sys.argv) > 1:
        for _, corta, _, _, antes, ahora in comparar(sys.argv[1]):
            print(*difflib.unified_diff(antes, ahora, "original/" + corta, "vendor/" + corta, lineterm=""), sep="\n")
        return
    tablas, resumen, sin_motivo = [], [], 0
    for crate in sorted(os.listdir(RAIZ + "/vendor")):
        if not os.path.isdir(f"{RAIZ}/vendor/{crate}"):
            continue
        filas, mas, menos, version = [], 0, 0, ""
        for version, corta, nuevo, borrado, antes, ahora in comparar(crate):
            cambios = [l for l in difflib.unified_diff(antes, ahora, lineterm="", n=0)][2:]
            s, r = (sum(l.startswith(c) for l in cambios) for c in "+-")
            mas, menos = mas + s, menos + r
            texto = "Borrado" if borrado else motivo(ahora) or "**sin explicar**"
            sin_motivo += texto == "**sin explicar**"
            filas.append(f"| `{corta}`{' (nuevo)' if nuevo else ''} | +{s} −{r} | {texto.replace('|', '¦')} |")
        resumen.append(f"| [{crate}](#{crate}) | {version} | {len(filas)} | +{mas} −{menos} |")
        tablas += [f"\n## {crate}\n", "| Archivo | Líneas | Primer motivo |", "|---|---|---|", *filas]
    texto = [
        "# Cambios locales en librerías ajenas\n",
        "Generado con `python pruebas/parches.py`; no se edita a mano. Un archivo puede tener varios",
        "cambios: aquí sale el primero y los demás están en el código, con «Cambio local de Oxido».\n",
        f"Archivos sin explicar: {sin_motivo} (muchos solo declaran un módulo o siguen un cambio de otro).\n",
        "| Librería | Versión | Archivos | Líneas |", "|---|---|---|---|", *resumen, *tablas,
    ]
    with open(RAIZ + "/vendor/PARCHES.md", "w", encoding="utf8", newline="\n") as f:
        f.write("\n".join(texto) + "\n")
    print(len(resumen), "librerías;", sin_motivo, "archivos sin explicar")


main()
