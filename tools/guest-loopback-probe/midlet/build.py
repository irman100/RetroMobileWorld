import struct,subprocess,tempfile,zipfile
from pathlib import Path
here=Path(__file__).resolve().parent
out=here/'out';out.mkdir(exist_ok=True)
attrs=['MIDlet-Name: Clock Probe','MIDlet-Vendor: Local Test','MIDlet-Version: 1.0.0','MIDlet-1: Loopback Probe,,ClockProbe','MicroEdition-Configuration: CLDC-1.1','MicroEdition-Profile: MIDP-2.0','MIDlet-Permissions-Opt: javax.microedition.io.Connector.http, javax.microedition.io.Connector.socket']
with tempfile.TemporaryDirectory() as work:
 subprocess.run(['java','-m','jdk.compiler/com.sun.tools.javac.Main','-source','8','-target','8','-g:none','-d',work]+[str(p) for p in sorted((here/'src').rglob('*.java'))],check=True)
 with zipfile.ZipFile(out/'ClockProbe.jar','w',zipfile.ZIP_DEFLATED) as jar:
  jar.writestr('META-INF/MANIFEST.MF','\r\n'.join(['Manifest-Version: 1.0']+attrs+['','']))
  for p in sorted(Path(work).glob('*.class')):
   b=bytearray(p.read_bytes());assert b[:4]==b'\xca\xfe\xba\xbe';b[4:8]=struct.pack('>HH',3,45)
   jar.writestr(p.name,b)
attrs.extend(['MIDlet-Jar-URL: ClockProbe.jar','MIDlet-Jar-Size: '+str((out/'ClockProbe.jar').stat().st_size)])
(out/'ClockProbe.jad').write_bytes(('\r\n'.join(attrs+['',''])).encode())
