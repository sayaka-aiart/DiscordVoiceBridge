"""Test the built archive outside the source tree; Windows only."""
import hashlib
import os
import subprocess
import tempfile
import zipfile
from pathlib import Path

root = Path(__file__).resolve().parents[1]
archive = root / "dist/1.0.1/DiscordVoiceBridge-1.0.1-win-x64.zip"
check = Path(tempfile.mkdtemp(prefix="音声 ZIP ")) / "DiscordVoiceBridge"
print(check,flush=True)
assert (archive.parent/"SHA256SUMS.txt").read_text().split()[0]==hashlib.sha256(archive.read_bytes()).hexdigest()
with zipfile.ZipFile(archive) as z:
    assert z.testzip() is None
    assert not any(Path(name).name.startswith(".env") or name.endswith(".dpapi") for name in z.namelist())
    z.extractall(check.parent)
assert (check/"使い方.html").is_file()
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
