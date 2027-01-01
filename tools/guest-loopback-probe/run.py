from pathlib import Path
import subprocess,os,time,sys,select
import argparse
parser=argparse.ArgumentParser(description="Read-only observers of original guest TCP; no forwarding.")
parser.add_argument("archive",type=Path,help="Owner-provided RM-614 ZIP, kept local")
parser.add_argument("probe_binary",type=Path,help="Compiled guest-loopback-probe")
parser.add_argument("new_private_dir",type=Path,help="New directory for temporary private captures")
args=parser.parse_args()
base=Path(__file__).resolve().parent
archive=str(args.archive.resolve(strict=True))
private=args.new_private_dir.resolve()
private.mkdir(mode=0o700,parents=False,exist_ok=False)
os.umask(0o077)
log=(private/'run.log').open('w',buffering=1)
serverlog=(private/'server.log').open('w',buffering=1)
sv=subprocess.Popen([sys.executable,str(base/'loopback.py')],stdout=serverlog,stderr=subprocess.STDOUT)
# The host-only request is separated from all guest observations.
time.sleep(.3)
assert sv.poll() is None, "local server failed"
import urllib.request
requester=urllib.request.build_opener(urllib.request.ProxyHandler({}))
try:
 with requester.open('http://127.0.0.1:18080/hello', timeout=1) as response:
  assert response.status==200 and response.read()==b'hello from the local owner test\n'
except BaseException:
 sv.terminate();sv.wait(timeout=4);raise
serverlog.write("HOST_SELFTEST_END\n")
p=subprocess.Popen([str(args.probe_binary.resolve(strict=True)),archive,str(private)],stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=subprocess.STDOUT,bufsize=1,text=True,env={**os.environ,'OWN_MIDLET':str(base/'midlet/out')})
def command(cmd):
 p.stdin.write(cmd+'\n');p.stdin.flush()
 final='OK '+cmd
 while True:
  line=p.stdout.readline()
  if not line:
   raise RuntimeError(f'guest probe exited {p.poll()} before {cmd}')
  log.write(line)
  if line.strip().startswith(('NET_CALL','NET_ISI','LOCAL_TCP','IFNET')): print(line.strip(),flush=True)
  if line.strip()==final:print(final,flush=True);return
def snap(label):
 command('snap')
 f=private/'private-screen.ppm'
 t=subprocess.run(['tesseract',str(f),'stdout','--psm','6'],capture_output=True,text=True)
 print(label,'|',' '.join(t.stdout.splitlines()),flush=True)
 if t.stdout: log.write('OCR '+label+' '+t.stdout.replace('\n',' | ')+'\n')
try:
 steps=['10922','key:60 46080','66560','key:43 5000','key:60 6500','key:60 6500','down:59 205','up:59 1200','down:57 205','up:57 1200','down:60 205','up:60 6500','down:57 205','up:57 1500','down:57 205','up:57 1500','down:57 205','up:57 1500','down:60 205','up:60 7500','6000']
 for cmd in steps:command(cmd)
 snap('BOOT_APP')
 command('netobserve')
 # Interactive via this harness's stdin, one guest command at a time.
 for line in sys.stdin:
  v=line.strip()
  if v=='end': break
  if v.startswith('view '):snap(v[5:])
  elif v:command(v)
finally:
 p.terminate()
 try:p.wait(timeout=4)
 except subprocess.TimeoutExpired:p.kill();p.wait()
 sv.terminate();sv.wait(timeout=4)
 log.close();serverlog.close()
