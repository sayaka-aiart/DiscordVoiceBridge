"""Build from the lockfile in a fresh directory. Never copy the development tree."""
import os
import json
import shutil
import subprocess
import tempfile
import zipfile
from pathlib import Path

root = Path(__file__).resolve().parents[1]
os.chdir(root)
target = root / "target"
target.mkdir(exist_ok=True)
out = root / "dist/1.2.0"
out.mkdir(parents=True,exist_ok=True)
stage = Path(tempfile.mkdtemp(dir=target, prefix="zip-")) / "DiscordVoiceBridge"
app = stage / "app"
app.mkdir(parents=True)
notices = app / "notices"
shutil.copytree("portable/notices", notices)
shutil.copyfile("vendor/vtc-obs-link/LICENSE", notices / "vtc-obs-link.txt")
node = Path(shutil.which("node.exe"))
version = subprocess.check_output([node, "-p", "process.version"], text=True).strip()
if subprocess.check_output([node,"-p","process.arch"],text=True).strip() != "x64":
    raise RuntimeError("Use x64 Node")
shutil.copyfile(node,app / "node.exe")
license_file = target / ("node-"+version+"-LICENSE.txt")
if not license_file.exists():
    subprocess.run(["curl.exe","-fsSL","--max-time","30","--remove-on-error",
        "https://raw.githubusercontent.com/nodejs/node/"+version+"/LICENSE",
        "-o",license_file],check=True)
if not license_file.read_bytes().startswith(b"Node.js is licensed"):
    raise RuntimeError("Node license unavailable")
shutil.copyfile(license_file,notices/"Node.txt")

for name in ("app.js","audio-api.js","commands.js","routes.js","levels.js","index.html",
             "package.json","package-lock.json"):
    shutil.copyfile(name,app/name)
subprocess.run([shutil.which("npm.cmd"),"ci","--omit=dev","--ignore-scripts","--no-audit",
                "--no-fund","--prefer-offline"],cwd=app,check=True,
                env={**os.environ,"NODE_USE_SYSTEM_CA":"1"})
packages=json.loads((app/"package-lock.json").read_text(encoding="utf8"))["packages"]
credits=["Node.js "+version,"vtc-obs-link 0.1.0 (Apache-2.0)","Opus (see opus.txt)"]
for key,meta in packages.items():
    if not key or not (app/key).is_dir(): continue
    if meta.get("dev"): raise RuntimeError(key)
    credits.append(key+" "+meta["version"]+" "+meta.get("license",""))
metadata = json.loads(subprocess.check_output(["cargo","metadata","--format-version","1","--locked",
                                               "--filter-platform","x86_64-pc-windows-msvc"]))
for crate in metadata["packages"]:
    if not crate.get("source"): continue
    label = crate["name"]+"-"+crate["version"]
    credits.append(label+" "+str(crate["license"]))
    for f in Path(crate["manifest_path"]).parent.iterdir():
        if f.is_file() and f.name.upper().startswith(("LICENSE","COPYING","NOTICE")):
            shutil.copyfile(f,notices/(label+"-"+f.name+".txt"))
(notices/"components.txt").write_text("\n".join(credits),encoding="utf8")
subprocess.run([app/"node.exe","-e",
    "require('discord.js');require('@discordjs/voice');require('@snazzah/davey');"
    "new (require('opusscript'))(48000,2,2049).delete()"],cwd=app,check=True)
subprocess.run(["cargo","build","--locked","--release","--target-dir","target/portable-build"],
    env={**os.environ,"RUSTFLAGS":"-C target-feature=+crt-static"},check=True)
shutil.copyfile(target/"portable-build/release/voice-link.exe",app/"voice-link.exe")
shutil.copyfile(target/"portable-build/release/bridge_output.dll",app/"voice-link.node")
csc=Path(os.environ["WINDIR"])/"Microsoft.NET/Framework64/v4.0.30319/csc.exe"
icon_tool=stage.parent/"draw-icon.exe"
icon=stage.parent/"bridge.ico"
subprocess.run([csc,"/nologo","/codepage:65001","/define:MAKE_ICON","/out:"+str(icon_tool),
                root/"portable/Artwork.cs"],check=True)
subprocess.run([icon_tool,icon],check=True)
subprocess.run([csc,"/nologo","/codepage:65001","/win32icon:"+str(icon),"/target:winexe","/platform:x64","/optimize+",
                "/reference:System.Security.dll","/out:"+str(stage/"DiscordVoiceBridge.exe"),
                root/"portable/Launcher.cs",root/"portable/Artwork.cs"],check=True)
shutil.copyfile("portable/使い方.html",stage/"使い方.html")
shutil.copyfile("LICENSE",stage/"LICENSE")
shutil.copyfile("API.md",stage/"API.md")
(stage/"examples").mkdir()
shutil.copyfile("examples/receive.js",stage/"examples/receive.js")
archive=out/"DiscordVoiceBridge-1.2.0-win-x64.zip"
with zipfile.ZipFile(stage.parent/"bundle.zip","w",zipfile.ZIP_DEFLATED,compresslevel=6) as bundle:
    for f in sorted(stage.rglob("*")):
        if not f.is_file(): continue
        if f.name.startswith(".env") or f.suffix.lower() in (".dpapi",".log",".pcm",".wav"):
            raise RuntimeError("Unexpected private file")
        bundle.write(f,f.relative_to(stage.parent))
os.replace(stage.parent/"bundle.zip",archive)
import hashlib
digest=hashlib.sha256(archive.read_bytes()).hexdigest()
(out/"SHA256SUMS.txt").write_text(digest+"  "+archive.name+"\n",encoding="ascii")
print(archive,archive.stat().st_size,digest)
