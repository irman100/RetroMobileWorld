"""One local server only; no outbound connections, no third-party domains."""
from http.server import BaseHTTPRequestHandler,HTTPServer
class Hello(BaseHTTPRequestHandler):
 def do_GET(self):
  iid=self.path == '/hello'
  print('LOCAL_HTTP_REQUEST expected_hello='+str(iid),flush=True)
  result=b'hello from the local owner test\n' if iid else b'not found\n'
  self.send_response(200 if iid else 404);self.send_header('Content-Length',str(len(result)));self.end_headers();self.wfile.write(result)
 def log_message(self,*args):pass
HTTPServer(('127.0.0.1',18080),Hello).serve_forever()
