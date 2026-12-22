"""faltan.py SALIDA [FILTRO…] — lo que falla en RustNav y pasa entero en Firefox y en Chrome.

SALIDA es un resultado de corre.py (vale comprimido, como base.jsonl.gz). Sin filtros da la cuenta por
carpetas; con ellos, cada archivo cuya ruta los contenga y sus dos primeros fallos. No cuenta las
pruebas que necesitan WebDriver, que corre.py no puede pasar.
interoperables.txt sale de los resultados publicados en wpt.fyi en diciembre de 2026."""
import collections, os, sys

from compara import leer, pasa

aqui = os.path.dirname(os.path.abspath(__file__))
comunes = set(open(aqui + "/interoperables.txt", encoding="utf8").read().split("\n"))
r = {u: x for u, x in leer(sys.argv[1]).items() if u in comunes and not x["s"].startswith("DRIVER")}
mal = {u: x for u, x in r.items() if not pasa(x)}
if len(sys.argv) == 2:
    carpeta = lambda u: "/".join(u.strip("/").split("/")[:2])
    todas = collections.Counter(map(carpeta, r))
    print("fallan", len(mal), "de", len(r))
    for nombre, n in collections.Counter(map(carpeta, mal)).most_common(40):
        print(f"{n:4}/{todas[nombre]:<4} {nombre}")
for u, x in mal.items():
    if any(f in u for f in sys.argv[2:]):
        fallos = [t for t in x["t"] if t[1] != "PASS"]
        print(u, x["s"][:60], f"{len(fallos)}/{len(x['t'])}", *(f"\n     {t[0][:75]} :: {t[2][:110]}" for t in fallos[:2]))
