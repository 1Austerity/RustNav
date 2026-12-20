import http.server,time
n={}
class S(http.server.BaseHTTPRequestHandler):
    protocol_version='HTTP/1.1'
    def log_message(s,*a): pass
    def do_GET(s):
        if s.path=='/':
            b=b"""<!doctype html><title>.</title><script>onload=async()=>{const o=[];for(const u of['/largo','/trozos']){for(let i=0;i<2;i++){try{o.push(u+' '+(i+1)+': '+(await(await fetch(u)).text()).length)}catch(e){o.push(u+' '+(i+1)+': '+e.name)}}}document.title='LISTO '+o.join(', ')}</script>"""
            s.send_response(200); s.send_header('Content-Type','text/html'); s.send_header('Content-Length',str(len(b))); s.end_headers(); s.wfile.write(b); return
        k=n[s.path]=n.get(s.path,0)+1; s.send_response(200); s.send_header('Content-Type','text/plain'); s.send_header('Cache-Control','max-age=3600')
        t=s.path=='/trozos'; s.send_header(*(('Transfer-Encoding','chunked') if t else ('Content-Length','1000'))); s.end_headers()
        c=400 if k==1 else 1000; s.wfile.write((b'%x\r\n'%c+b'x'*c+b'\r\n') if t else b'x'*c); s.wfile.flush()
        if k==1: time.sleep(.1); s.close_connection=True
        elif t: s.wfile.write(b'0\r\n\r\n')
http.server.ThreadingHTTPServer(('127.0.0.1',8131),S).serve_forever()
