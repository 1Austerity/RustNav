"""avisos.py [Cargo.lock]: fallos de seguridad publicados de las librerías que usa RustNav.

Pregunta a https://osv.dev, que incluye la base de RustSec, por las versiones de Cargo.lock. Solo
envía nombres y versiones de librerías públicas. De las de `vendor/` pregunta por la versión original:
un aviso puede estar ya corregido en la copia. Termina con 1 si hay algún aviso sin anotar abajo.
"""
import json
import pathlib
import sys
import tomllib
import urllib.request

RAIZ = pathlib.Path(__file__).resolve().parent.parent

# Avisos revisados que no afectan, con el motivo.
REVISADOS = {
    "RUSTSEC-2026-0594": "solo afecta a procesos que usan fork(), que Windows no tiene; la trae webdriver",
    "RUSTSEC-2026-0459": "hay que poder escribir archivos en el perfil del usuario; ninguna web puede",
}


def pide(ruta, datos=None):
    peticion = urllib.request.Request(
        "https://api.osv.dev/v1/" + ruta,
        json.dumps(datos).encode() if datos is not None else None,
        {"Content-Type": "application/json"},
    )
    with urllib.request.urlopen(peticion, timeout=60) as respuesta:
        return json.load(respuesta)


def main():
    lock = pathlib.Path(sys.argv[1]) if len(sys.argv) > 1 else RAIZ / "Cargo.lock"
    paquetes = tomllib.loads(lock.read_text(encoding="utf8"))["package"]
    copias = {
        tomllib.loads(f.read_text(encoding="utf8"))["package"]["name"]
        for f in (RAIZ / "vendor").glob("*/Cargo.toml")
    }
    usados = [
        (p["name"], p["version"])
        for p in paquetes
        if p.get("source", "").startswith("registry+") or p["name"] in copias
    ]
    hallados = []
    for i in range(0, len(usados), 500):
        lote = usados[i : i + 500]
        consultas = [
            {"package": {"name": n, "ecosystem": "crates.io"}, "version": v} for n, v in lote
        ]
        for paquete, resultado in zip(lote, pide("querybatch", {"queries": consultas})["results"]):
            hallados += [(paquete, aviso["id"]) for aviso in resultado.get("vulns", [])]
    # El mismo aviso suele estar dos veces, con su nombre de RustSec y con el de GitHub.
    sin_anotar = 0
    vistos = set()
    for (nombre, version), codigo in sorted(hallados, key=lambda h: (h[0], h[1].startswith("GHSA"))):
        ficha = pide(f"vulns/{codigo}")
        nombres = {codigo, *ficha.get("aliases", [])}
        if vistos & nombres:
            continue
        vistos |= nombres
        clase = next(
            (a["database_specific"]["informational"] for a in ficha.get("affected", [])
             if (a.get("database_specific") or {}).get("informational")),
            "FALLO",
        )
        motivo = next((REVISADOS[n] for n in nombres if n in REVISADOS), None)
        sin_anotar += motivo is None and clase == "FALLO"
        print(f"{clase:13} {nombre} {version}  {codigo}  {ficha.get('summary', '')}"
              + (f"  [revisado: {motivo}]" if motivo else ""))
    print(f"{len(usados)} librerías, {sin_anotar} fallos sin revisar")
    return 1 if sin_anotar else 0


if __name__ == "__main__":
    sys.exit(main())
