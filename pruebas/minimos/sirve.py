import http.server,os,time
D=os.path.dirname(os.path.abspath(__file__)); vistos=[]
class S(http.server.BaseHTTPRequestHandler):
    protocol_version='HTTP/1.1'
    def log_message(s,*a): pass
    def da(s,b,t='text/html; charset=utf-8',**h):
        s.send_response(200); s.send_header('Content-Type',t); s.send_header('Content-Length',str(len(b))); s.send_header('Cache-Control','no-store')
        if 'aislada' in s.path: s.send_header('Cross-Origin-Opener-Policy','same-origin'); s.send_header('Cross-Origin-Embedder-Policy','require-corp')
        s.end_headers(); s.wfile.write(b)
    def do_GET(s):
        p=s.path.split('?')[0]
        if p=='/vistos': return s.da(','.join(vistos).encode(),'text/plain')
        if p.startswith('/img'): vistos.append(s.path); return s.da(b'<svg xmlns="http://www.w3.org/2000/svg" width="20" height="20"><rect width="20" height="20" fill="red"/></svg>','image/svg+xml')
        if p=='/corta':
            s.send_response(200); s.send_header('Content-Type','text/plain'); s.send_header('Content-Length','1000'); s.end_headers(); s.wfile.write(b'x'*400); s.wfile.flush(); time.sleep(.1); s.close_connection=True; return
        if p=='/trozos':
            s.send_response(200); s.send_header('Content-Type','text/plain'); s.send_header('Transfer-Encoding','chunked'); s.end_headers()
            for i in range(4): s.wfile.write(b'5\r\nhola%d\r\n'%i); s.wfile.flush(); time.sleep(.15)
            s.wfile.write(b'0\r\n\r\n'); return
        f=D+(p.replace('/aislada','/index.html') if p!='/' else '/index.html')
        if os.path.isfile(f): return s.da(open(f,'rb').read(),'text/javascript' if f.endswith('.js') else 'text/html; charset=utf-8')
        s.send_error(404)
http.server.ThreadingHTTPServer(('127.0.0.1',8130),S).serve_forever()
