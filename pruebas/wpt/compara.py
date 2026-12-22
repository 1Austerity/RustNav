"""compara.py ANTES DESPUES — cambios de resultado, prueba a prueba. Admite archivos .gz."""
import gzip, json, sys


def leer(ruta):
    with (gzip.open if ruta.endswith(".gz") else open)(ruta, "rt", encoding="utf8") as f:
        return {(d := json.loads(l))["u"]: d for l in f}


def pasa(r):
    return bool(r["s"].startswith("OK") and r["t"] and all(x[1] == "PASS" for x in r["t"]))


def casos(r):
    return sum(x[1] == "PASS" for x in r["t"])


def main():
    a, b = leer(sys.argv[1]), leer(sys.argv[2])
    archivos, suma = ([sum(map(f, x.values())) for x in (a, b)] for f in (pasa, casos))
    print(len(a), len(b), "pasan", archivos[0], "->", archivos[1], "| casos", suma[0], "->", suma[1])
    for e in ("CAIDA", "COLGADO", "LIMITE"):
        print(e, *(sum(r["s"] == e for r in x.values()) for x in (a, b)))
    for u in (u for u in a if u in b):
        x, y = a[u], b[u]
        if pasa(x) == pasa(y) and casos(x) == casos(y) and not {x["s"], y["s"]} & {"CAIDA", "COLGADO"}:
            continue
        peor = casos(y) < casos(x) or pasa(x) > pasa(y)
        cambio = "PEOR " if peor else "MEJOR" if casos(y) > casos(x) else "IGUAL"
        print(cambio, u, x["s"][:20], casos(x), "->", y["s"][:20], casos(y), "/", len(y["t"]))


if __name__ == "__main__":
    main()
