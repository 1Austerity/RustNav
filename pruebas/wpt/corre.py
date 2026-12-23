"""Pasa pruebas reales de wpt.live en RustNav. corre.py EXE LISTA SALIDA [N] — LISTA: una ruta por línea.
Necesita un ejecutable compilado con la función `pruebas` y ANGLE (libEGL.dll, libGLESv2.dll) a su lado.
Después, compara.py ANTES DESPUES dice qué ha cambiado. Repite las que empeoren: varias dependen del tiempo."""
import http.server,json,os,shutil,subprocess,sys,tempfile,threading,time
exe,lista,salida=sys.argv[1:4]; N=int(sys.argv[4]) if len(sys.argv)>4 else 4
PUERTO=int(os.environ.get('WPT_PUERTO','8127')); AQUI=tempfile.mkdtemp(prefix='rustnav-wpt-').replace('\\','/'); BASE=lambda r: ('https' if '.https.' in r else 'http')+'://wpt.live'+r
cola=[l.strip() for l in open(lista,encoding='utf8') if l.strip()][::-1]; total=len(cola)
cerrojo=threading.Lock(); out=open(salida,'w',encoding='utf8'); hechas=0
class P: pass
obreros=[P() for _ in range(N)]
INICIO=r'''
if(window===top&&location.host==='wpt.live'){(()=>{const F=window.fetch.bind(window),ST=window.setTimeout.bind(window),J=JSON.stringify,url=location.pathname+location.search;let fin=false;
const manda=(estado,tests)=>{if(fin)return;fin=true;const d=!!document.querySelector('script[src*="testdriver.js"]');F('http://127.0.0.1:PUERTO/W',{method:'POST',body:J({u:url,s:estado,d,t:tests,oculta:document.hidden})}).then(r=>r.text()).then(u=>{if(u)location.replace(u)})};
let parciales=[];const S=['PASS','FAIL','TIMEOUT','NOTRUN','PRECONDITION_FAILED'],H=['OK','ERROR','TIMEOUT','PRECONDITION_FAILED'];const t=x=>[x.name,S[x.status],String(x.message||'').slice(0,300)];
const PL=HTMLMediaElement.prototype.play;HTMLMediaElement.prototype.play=function(){this.muted=true;return PL.call(this)};let v;Object.defineProperty(window,'add_completion_callback',{configurable:true,enumerable:true,get:()=>v,set(f){v=f;Promise.resolve().then(()=>{window.add_result_callback(x=>parciales.push(t(x)));f((ts,h)=>manda(H[h.status]+(h.message?': '+String(h.message).slice(0,300):''),ts.map(t)))})}});
document.addEventListener('DOMContentLoaded',()=>{if(document.querySelector('script[src*="testdriver.js"]'))manda('DRIVER',[])});ST(()=>manda('LIMITE',parciales),document.querySelector('meta[name=timeout]')?32000:16000);
})()}
'''
def siguiente(o):
    global hechas
    with cerrojo:
        o.vistas+=1
        o.actual=cola.pop() if cola else None; o.desde=time.time(); return o.actual
def anota(r):
    global hechas
    with cerrojo:
        out.write(json.dumps(r,ensure_ascii=False)+'\n'); out.flush(); hechas+=1
class S(http.server.BaseHTTPRequestHandler):
    def log_message(s,*a): pass
    def do_POST(s):
        o=obreros[int(s.path[1:])]; r=json.loads(s.rfile.read(int(s.headers['Content-Length']))); u=''
        # Si la prueba ha dejado delante una ventana emergente, la siguiente se quedaría detrás, sin fotogramas.
        tapada=r.pop('oculta',False)
        if o.actual and r['u']==o.actual:
            anota(r)
            if tapada or o.vistas>=40: o.renovar=True
            else: n=siguiente(o); u=BASE(n) if n else ''
            if not u and not o.renovar: o.fin=True
        s.send_response(200); s.send_header('Access-Control-Allow-Origin','*'); s.send_header('Content-Type','text/plain'); b=u.encode(); s.send_header('Content-Length',str(len(b))); s.end_headers(); s.wfile.write(b)
srv=http.server.ThreadingHTTPServer(('127.0.0.1',PUERTO),S); threading.Thread(target=srv.serve_forever,daemon=True).start()
def cierra(o):
    if o.p and o.p.poll() is None: o.p.kill(); o.p.wait()
def obrero(i):
    o=obreros[i]; o.p=None; o.fin=False
    while True:
        o.vistas=0; o.renovar=False
        if not siguiente(o): break
        d=f'{AQUI}/perfil-{os.getpid()}-{i}'; shutil.rmtree(d,ignore_errors=True); os.makedirs(d,exist_ok=True)
        json.dump({'tema':'Claro','solo_https':False,'bloquear_rastreadores':False,'bloquear_emergentes':False,'suspender_pestanas':False},open(d+'/ajustes.json','w'))
        open(d+'/inicio.js','w').write(INICIO.replace('PUERTO',str(PUERTO)).replace('/W',f'/{i}'))
        reg=open(f'{AQUI}/obrero-{i}.log','ab')
        o.p=subprocess.Popen([exe,BASE(o.actual)],stderr=reg,env=dict(os.environ,NAVEGADOR_DATOS=d,RUSTNAV_INICIO=d+'/inicio.js',RUST_LOG='error',RUSTNAV_MUDO='1'))
        o.desde=time.time()
        while not(o.fin or o.renovar):
            time.sleep(.1); muerto=o.p.poll() is not None
            if muerto or time.time()-o.desde>42:
                if o.actual: anota({'u':o.actual,'s':'CAIDA' if muerto else 'COLGADO','d':False,'t':[]})
                break
        cierra(o)
        if o.fin: break
ini=time.time(); H=[threading.Thread(target=obrero,args=(i,)) for i in range(N)]
for h in H: h.start()
for h in H: h.join()
for i in range(N): shutil.rmtree(f'{AQUI}/perfil-{os.getpid()}-{i}',ignore_errors=True)
print(f'{hechas}/{total} en {time.time()-ini:.0f} s')
print('registros en',AQUI)
