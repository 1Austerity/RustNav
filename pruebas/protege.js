// Fabrica tests/protegido_*.mp4: pasa un MP4 corriente a MP4 por trozos, claro y cifrado (CENC,
// AES-CTR), una pista por archivo. La clave y su dirección son del servidor público de pruebas de
// PlayReady: no protegen nada. `node pruebas/protege.js tests/pantalla.mp4 CARPETA [VECES]`
const fs = require("fs"), crypto = require("crypto");
const [,, entrada, salida, vueltas = "1"] = process.argv;
const d = fs.readFileSync(entrada);
const KID = Buffer.from(Array.from({ length: 16 }, (_, n) => n + 1)), CLAVE = Buffer.from("00112233445566778899aabbccddeeff", "hex");
const u32 = (...n) => { const b = Buffer.alloc(4 * n.length); n.forEach((v, i) => b.writeUInt32BE(v >>> 0, 4 * i)); return b; };
const caja = (t, ...p) => { const c = Buffer.concat(p); return Buffer.concat([u32(c.length + 8), Buffer.from(t, "latin1"), c]); };
function hijas(a, b) { const r = []; while (a + 8 <= b) { const s = d.readUInt32BE(a); r.push({ t: d.toString("latin1", a + 4, a + 8), a: a + 8, b: a + s, todo: d.subarray(a, a + s) }); a += s; } return r; }
const una = (c, ...ruta) => ruta.reduce((x, t) => x && hijas(x.a, x.b).find(h => h.t === t), c);
const raiz = { a: 0, b: d.length }, moov = una(raiz, "moov");
const tabla = (c, ancho, desde = 8) => { const n = d.readUInt32BE(c.a + desde - 4), r = []; for (let i = 0; i < n; i++) r.push(Array.from({ length: ancho }, (_, k) => d.readUInt32BE(c.a + desde + 4 * (i * ancho + k)))); return r; };
// GUID de PlayReady: los tres primeros campos van al revés que en CENC.
const guid = k => Buffer.from([3, 2, 1, 0, 5, 4, 7, 6, 8, 9, 10, 11, 12, 13, 14, 15].map(i => k[i]));
function pssh() {
  const url = "https://test.playready.microsoft.com/service/rightsmanager.asmx?cfg=(persist:false,contentkey:" + CLAVE.toString("base64") + ",kid:" + guid(KID).toString("base64") + ",sl:" + (process.env.SL || 150) + ")";
  const x = Buffer.from(`<WRMHEADER xmlns="http://schemas.microsoft.com/DRM/2007/03/PlayReadyHeader" version="4.0.0.0"><DATA><PROTECTINFO><KEYLEN>16</KEYLEN><ALGID>AESCTR</ALGID></PROTECTINFO><KID>${guid(KID).toString("base64")}</KID><LA_URL>${url}</LA_URL></DATA></WRMHEADER>`, "utf16le");
  const c = Buffer.alloc(10); c.writeUInt32LE(x.length + 10, 0); c.writeUInt16LE(1, 4); c.writeUInt16LE(1, 6); c.writeUInt16LE(x.length, 8);
  return caja("pssh", u32(0), Buffer.from("9a04f07998404286ab92e65be0885f95", "hex"), u32(x.length + 10), c, x);
}
for (const trak of hijas(moov.a, moov.b).filter(h => h.t === "trak")) {
  const mdia = una(trak, "mdia"), stbl = una(mdia, "minf", "stbl"), video = !!una(mdia, "minf", "vmhd"), nombre = video ? "video" : "audio";
  const escala = d.readUInt32BE(una(mdia, "mdhd").a + 12), z = una(stbl, "stsz"), fijo = d.readUInt32BE(z.a + 4), num = d.readUInt32BE(z.a + 8);
  const tam = Array.from({ length: num }, (_, i) => fijo || d.readUInt32BE(z.a + 12 + 4 * i)), dur = tabla(una(stbl, "stts"), 2).flatMap(([n, v]) => Array(n).fill(v));
  const cts = una(stbl, "ctts") ? tabla(una(stbl, "ctts"), 2).flatMap(([n, v]) => Array(n).fill(v)) : null, sync = una(stbl, "stss") ? new Set(tabla(una(stbl, "stss"), 1).map(x => x[0])) : null;
  const sc = tabla(una(stbl, "stsc"), 3), co = tabla(una(stbl, "stco"), 1).map(x => x[0]); let i = 0; const muestras = [];
  co.forEach((pos, c) => { const n = sc.filter(x => x[0] <= c + 1).at(-1)[1]; for (let k = 0; k < n && i < num; k++, i++) { muestras.push({ datos: d.subarray(pos, pos + tam[i]), dur: dur[i], cts: video && cts ? cts[i] | 0 : 0, clave: !sync || sync.has(i + 1) }); pos += tam[i]; } });
  const total = muestras.reduce((s, m) => s + m.dur, 0), id = d.readUInt32BE(una(trak, "tkhd").a + 12), sd = una(stbl, "stsd"), ent = hijas(sd.a + 8, sd.b)[0];
  for (const cifrado of [false, true]) {
    let entrada = ent.todo;
    if (cifrado) { const frma = caja("frma", Buffer.from(ent.t)), schm = caja("schm", u32(0), Buffer.from("cenc"), u32(0x10000)), schi = caja("schi", caja("tenc", u32(0), Buffer.from([0, 0, 1, 8]), KID));
      entrada = caja(video ? "encv" : "enca", ent.todo.subarray(8), caja("sinf", frma, schm, schi)); }
    const lleno = u32(0, 0), nst = caja("stbl", caja("stsd", u32(0, 1), entrada), caja("stts", lleno), caja("stsc", lleno), caja("stsz", u32(0, 0, 0)), caja("stco", lleno));
    const minf = una(mdia, "minf"), nminf = caja("minf", ...hijas(minf.a, minf.b).filter(h => h.t !== "stbl").map(h => h.todo), nst);
    const cero = (c, en) => { const b = Buffer.from(c); b.writeUInt32BE(0, en); return b; };
    const nmdia = caja("mdia", cero(una(mdia, "mdhd").todo, 24), una(mdia, "hdlr").todo, nminf);
    const init = Buffer.concat([caja("ftyp", Buffer.from("iso5"), u32(1), Buffer.from("iso5dash")), caja("moov", cero(una(moov, "mvhd").todo, 24), caja("trak", cero(una(trak, "tkhd").todo, 28), nmdia), caja("mvex", caja("trex", u32(0, id, 1, 0, 0, 0))), ...(cifrado ? [pssh()] : []))]);
    const partes = [init]; let sec = 0;
    for (let v = 0; v < +vueltas; v++) { let t = v * total;
      const grupos = []; muestras.forEach((m, k) => { if (!k || (video ? m.clave : k % 48 === 0)) grupos.push([]); grupos.at(-1).push(m); });
      for (const g of grupos) { sec++; const ivs = [];
        const datos = g.map((m, k) => { if (!cifrado) return m.datos; const iv = Buffer.concat([u32(sec), u32(k)]), cif = crypto.createCipheriv("aes-128-ctr", CLAVE, Buffer.concat([iv, Buffer.alloc(8)]));
          if (!video) { ivs.push(iv); return cif.update(m.datos); }
          const sub = [], out = Buffer.from(m.datos); for (let p = 0; p < out.length;) { const n = 4 + out.readUInt32BE(p), tipo = out[p + 4] & 31, claro = tipo === 1 || tipo === 5 ? Math.min(n, 16 + (Math.max(0, n - 16) % 16)) : n; cif.update(out.subarray(p + claro, p + n)).copy(out, p + claro); sub.push([claro, n - claro]); p += n; }
          ivs.push(Buffer.concat([iv, Buffer.from([sub.length >> 8, sub.length & 255]), ...sub.map(([c, e]) => Buffer.concat([Buffer.from([c >> 8, c & 255]), u32(e)]))])); return out; });
        const senc = caja("senc", u32(video ? 2 : 0, g.length), ...ivs), saiz = video ? caja("saiz", u32(0), Buffer.from([0]), u32(g.length), Buffer.from(ivs.map(x => x.length))) : caja("saiz", u32(0), Buffer.from([8]), u32(g.length));
        const tfdt = caja("tfdt", u32(0x1000000, 0, t)), tfhd = caja("tfhd", u32(0x20000, id));
        const moof = (off, saio) => { const trun = caja("trun", u32(0x01000F01, g.length, off), ...g.map((m, k) => u32(m.dur, datos[k].length, m.clave ? 0x2000000 : 0x1010000, m.cts)));
          return caja("moof", caja("mfhd", u32(0, sec)), caja("traf", tfhd, tfdt, trun, ...(cifrado ? [saiz, caja("saio", u32(0, 1, saio)), senc] : []))); };
        const largo = moof(0, 0).length; partes.push(moof(largo + 8, largo - senc.length + 16), caja("mdat", ...datos)); t += g.reduce((s, m) => s + m.dur, 0); } }
    fs.writeFileSync(`${salida}/${nombre}-${cifrado ? "cifrado" : "claro"}.mp4`, Buffer.concat(partes));
  }
  console.log(nombre, muestras.length, "muestras", total / escala, "s", ent.t);
}
fs.writeFileSync(`${salida}/pssh.bin`, pssh());
