"""Test the built archive outside the source tree; Windows only."""
import hashlib
import os
import subprocess
import tempfile
import zipfile
from pathlib import Path

root = Path(__file__).resolve().parents[1]
archive = root / "dist/1.2.0/DiscordVoiceBridge-1.2.0-win-x64.zip"
check = Path(tempfile.mkdtemp(prefix="音声 ZIP ")) / "DiscordVoiceBridge"
print(check,flush=True)
assert (archive.parent/"SHA256SUMS.txt").read_text().split()[0]==hashlib.sha256(archive.read_bytes()).hexdigest()
with zipfile.ZipFile(archive) as z:
    assert z.testzip() is None
    assert not any(Path(name).name.startswith(".env") or name.endswith(".dpapi") for name in z.namelist())
    z.extractall(check.parent)
assert (check/"使い方.html").is_file()
assert (check/"LICENSE").read_bytes() == (root/"LICENSE").read_bytes()
assert (check/"app/notices/vtc-obs-link.txt").read_bytes() == (root/"vendor/vtc-obs-link/LICENSE").read_bytes()
win=Path(os.environ["WINDIR"])
csc=win/"Microsoft.NET/Framework64/v4.0.30319/csc.exe"
subprocess.run([csc,"/nologo","/codepage:65001","/reference:System.Security.dll",
    "/platform:x64","/out:Check.exe",root/"portable/Check.cs"],cwd=check,check=True)
env={**os.environ,"PATH":str(win/"System32")+";"+str(win)}
for key in ("NODE_PATH","NODE_OPTIONS","DISCORD_BOT_TOKEN"):
    env.pop(key,None)
subprocess.run([check/"Check.exe"],cwd=check,env=env,timeout=150,check=True)
subprocess.run([check/"app/node.exe","-e",
    "require('@snazzah/davey'); const Opus=require('opusscript');"
    "let o=new Opus(48000,2,2049); if(o.decode(o.encode(Buffer.alloc(3840),960)).length!==3840) process.exit(1);"
    "o.delete(); console.log('DAVE + Opus OK')"],cwd=check/"app",env=env,check=True)
(root/"target/launcher-preview.png").write_bytes((check/"preview.png").read_bytes())

# Run the distributed receiver against a fresh portable demo with isolated ports.
import json
import time
import urllib.request
import uuid
import re
base="http://127.0.0.1:47848"
external="http://127.0.0.1:47849"
def control(action,**params):
    req=urllib.request.Request(base+"/api",json.dumps(dict(action=action,**params)).encode(),
        {"X-Bridge":"1","Origin":base,"Content-Type":"application/json"})
    with urllib.request.urlopen(req,timeout=3) as res:
        return json.load(res)
def participants():
    with urllib.request.urlopen(external+"/v1/participants",timeout=3) as res:
        return [p["userId"] for p in json.load(res)["participants"]]
node=check/"app/node.exe"
with subprocess.Popen([node,"app.js","--portable","--demo"],cwd=check/"app",
        env=dict(env,BRIDGE_PORT="47848",VTC_LINK_BASE="ZipTest"+uuid.uuid4().hex),
        stdin=subprocess.PIPE,stdout=subprocess.PIPE) as demo:
    try:
        assert demo.stdout.readline().strip()==base.encode()
        for _ in range(100):
            if control("join",id="demo")["external"]["online"]: break
            time.sleep(.05)
        person=dict(room="demo",id="1")
        control("route",slot=1,**person)
        assert participants()==[]
        control("ws",enabled=True,**person)
        second=dict(room="demo",id="2")
        control("route",slot=1,**second)
        control("rename",room="demo",slot=1,name="赤チーム")
        time.sleep(.3)
        grouped=control("assign",room="demo",id="3",slot=1)
        assert len(grouped["groups"])==1 and grouped["groups"][0]["level"]>-60
        assert grouped["groups"][0]["name"]=="赤チーム"
        assert participants()==["1"]
        print("Portable OBS group + individual WebSocket OK")
        control("route",slot=0,**second)
        control("route",slot=0,**person)
        assert participants()==["1"]
        with subprocess.Popen([node,"examples/receive.js","1","--continuous"],cwd=check,
                env=dict(env,BRIDGE_AUDIO_URL="ws://127.0.0.1:47849/audio"),
                stdout=subprocess.PIPE) as client:
            try:
                time.sleep(2)
                control("ws",enabled=False,**person)
                assert participants()==[]
                time.sleep(.2)
                demo.stdin.close()
                data=client.communicate(timeout=10)[0]
                assert client.returncode==0 and b"stream_end" in data and re.search(rb"peak: [1-9][0-9]+",data), data[:900]
                print("Portable WebSocket + API + sample OK")
            finally:
                if client.poll() is None: client.kill()
    finally:
        demo.stdin.close()
        try: demo.wait(timeout=5)
        except subprocess.TimeoutExpired: demo.kill()
