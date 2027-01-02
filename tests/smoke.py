"""Integration checks for the actual Winc plugin, without changing Winc's settings."""
import argparse
import json
from pathlib import Path
import shutil
import subprocess
import tempfile
from zipfile import ZipFile, ZIP_DEFLATED
from host import Host, PROGRAM, ROOT, click, png

SHOTS = ROOT / "build" / json.loads((ROOT/"plugins/archive-preview/plugin.json").read_bytes())["version"]


def expect_call(h, method):
    msg = h.history[-2]
    assert msg.get("method") == "winc/"+method, (method,h.history[-3:])
    return msg


def locked(h, path, key, shots):
    h.open(path)
    h.frame()
    h.frame(events=[{"type":"key", "key":"Enter"}])
    prompt = expect_call(h, "showInput")
    assert prompt["params"]["password"] and prompt["params"]["value"] == ""
    h.write(id=prompt["id"], result={"value":None})
    h.expect("redrawCanvas")
    before = h.frame(out=SHOTS/"locked.png" if shots else None)
    h.frame(events=[{"type":"key","key":"Enter"}])
    ask = expect_call(h,"showInput")
    assert ask["params"]["password"]
    h.write(id=ask["id"],result={"value":"deliberately-wrong"})
    retry = h.expect("showInput")
    assert retry["params"]["password"] and not retry["params"]["value"]
    h.expect("redrawCanvas")
    h.write(id=retry["id"],result={"value":key})
    h.expect("redrawCanvas")
    after = h.frame(out=SHOTS/"unlocked.png" if shots else None)
    assert before != after
    assert "deliberately-wrong" not in json.dumps(h.history) and key not in json.dumps(h.history,ensure_ascii=False)
    h.tab += 1
    h.open(path)
    h.frame()
    h.frame(events=click(78,145))
    prompt = expect_call(h, "showInput")
    assert prompt["params"]["password"] and not prompt["params"]["value"]
    h.event("pageClosed")
    cancel = h.receive()
    assert cancel["method"] == "$/cancelRequest"
    h.tab -= 1
    assert h.frame() == after
    h.event("pageClosed")
    print("PASS",path.name,"masked entry, cancel, retry, correct key and tab isolation")


def mixed(h, path, key):
    with ZipFile(path, "a", ZIP_DEFLATED) as z:
        z.writestr("public/note.txt", "plain text")
    h.open(path)
    plain = h.frame()
    # The encrypted Readme is larger than the public folder and sorts first.
    h.frame(events=[{"type":"key", "key":"Home"}])
    before = len(h.history)
    h.frame(events=[{"type":"key", "key":"ArrowDown"}])
    assert not any(m.get("method") == "winc/showInput" for m in h.history[before:])
    h.frame(events=click(75,145))
    prompt = expect_call(h, "showInput")
    assert prompt["params"]["password"] and "Readme.txt" in prompt["params"]["title"]
    h.write(id=prompt["id"], result={"value":None})
    h.expect("redrawCanvas")
    before = len(h.history)
    h.frame(events=click(75,171))
    h.frame(events=click(75,171))
    assert h.frame(events=click(75,197)) == plain
    assert not any(m.get("method") == "winc/showInput" for m in h.history[before:])
    h.frame(events=click(75,145))
    prompt = expect_call(h, "showInput")
    h.write(id=prompt["id"], result={"value":key})
    h.expect("redrawCanvas")
    decrypted = h.frame()
    before = len(h.history)
    assert h.frame(events=click(75,197)) == plain
    assert h.frame(events=click(75,145)) == decrypted
    assert not any(m.get("method") == "winc/showInput" for m in h.history[before:])
    h.event("pageClosed")
    print("PASS mixed archive, folders, cleartext, deferred prompt and password reuse")


def basic(h,tmp,shots):
    sample = tmp/"工程 压缩包.Zip"
    with ZipFile(sample, "w", ZIP_DEFLATED) as z:
        z.writestr("作品/示例.json",json.dumps(dict(name="示例",version=1,files=["README.md","index.js"]),ensure_ascii=False))
        z.writestr("作品/assets/empty.txt","")
        z.writestr("作品/说明.txt","点击目录展开。\n不需要解压到磁盘。")
        z.writestr("empty/","")
        z.writestr("../not-written.txt","path test")
        for i in range(90):
            z.writestr("src/example-%03d.rs"%i, "fn main() {}\n")
    h.open(sample)
    first = h.frame(out=SHOTS/"zip.png" if shots else None)
    assert first == h.frame()
    assert first[:4] == bytes.fromhex("f7f9fcff")
    h.write(method="winc/appearanceChanged", params={"dark": True})
    h.expect("redrawCanvas")
    dark = h.frame(out=SHOTS/"dark.png" if shots else None)
    assert dark[:4] == bytes.fromhex("25282dff") and dark != first
    h.write(method="winc/appearanceChanged", params={"dark": False})
    h.expect("redrawCanvas")
    assert first == h.frame()
    print("PASS light initialization and live theme changes")
    assert (tmp.parent/"not-written.txt").exists() is False
    assert h.frame(events=click(72,119)) != first
    h.frame(events=click(72,119))
    for w,height in [(320,301),(516,398),(738,500),(143,170),(3,4)]:
        h.frame(w,height)
    h.frame(360,315,inline=True)
    h.frame()
    h.frame(events=click(1102,38))
    query = expect_call(h,"showInput")
    assert not query["params"].get("password")
    h.write(id=query["id"],result={"value":"src/"})
    h.expect("redrawCanvas")
    filtered = h.frame()
    assert filtered != first
    assert h.frame(events=[{"type":"wheel","dy":1200,"x":300,"y":225}]) != filtered
    h.frame(events=click(1102,38))
    h.frame(events=click(1016,36))
    picker = expect_call(h,"chooseFile")
    h.write(id=picker["id"],result={"paths":[str(sample)]})
    h.expect("redrawCanvas")
    h.frame(out=SHOTS/"delta.png" if shots else None)
    h.event("pageClosed")
    print("PASS file tree, Unicode names, search, scrolling, compare, small viewports and both frame transports")
    art = tmp/"tile.png"
    png(art, 24, 16, bytes([23,190,144,255])*24*16)
    images = tmp/"图像.ZIP"
    with ZipFile(images, "w", ZIP_DEFLATED) as z:
        z.write(art,"图片/图标.png")
    h.open(images)
    sample_pixels = h.frame()
    assert bytes([23,190,144,255])*5 in sample_pixels
    h.event("pageClosed")
    print("PASS rendered pixels from PNG inside ZIP")
    empty = tmp/"empty.zip"
    with ZipFile(empty,"w"):
        pass
    h.open(empty)
    h.frame()
    h.event("pageClosed")
    empty.write_bytes(b"not an archive")
    h.open(empty)
    h.frame()
    h.event("pageClosed")
    h.event("pageOpened",path="/remote.apk",remote={"host":"example"})
    assert h.expect("render")["params"]["nodes"][0]["tone"] == "warning"
    print("PASS empty, corrupted and remote files")


def apk(h,path,shots):
    h.open(path)
    frame = h.frame(1160,746,scale=2,out=SHOTS/"apk-hd.png" if shots else None)
    assert frame[3] == 255
    h.frame(1160,746,scale=1,out=SHOTS/"apk.png" if shots else None)
    h.frame(430,562)
    h.frame()
    h.frame(events=click(1101,38))
    find = expect_call(h,"showInput")
    h.write(id=find["id"],result={"value":"AndroidManifest.xml"})
    h.expect("redrawCanvas")
    h.frame(out=SHOTS/"manifest.png" if shots else None)
    h.event("pageClosed")
    print("PASS APK, Retina and decoded manifest preview")


def run(exe, arch, target, shots):
    if shots:
        SHOTS.mkdir(parents=True, exist_ok=True)
    h=Host(exe,arch=arch)
    try:
        with tempfile.TemporaryDirectory() as folder:
            tmp=Path(folder)
            basic(h,tmp,shots)
            key="mock-preview-password"
            (tmp/"Readme.txt").write_text("Archive Preview\n\nThis is a local, password-protected test file.\n这是一个加密预览测试。\n", encoding="utf-8")
            seven = shutil.which("7zz") or shutil.which("7z")
            if not seven and Path("C:/Program Files/7-Zip/7z.exe").is_file():
                seven = "C:/Program Files/7-Zip/7z.exe"
            if shutil.which("zip"):
                subprocess.run(["zip","-q","-P",key,"protected.zip","Readme.txt"],cwd=tmp,check=True)
            else:
                subprocess.run([seven,"a","-tzip","-mem=ZipCrypto","-p"+key,"protected.zip","Readme.txt"],
                               cwd=tmp,check=True,stdout=subprocess.DEVNULL)
            locked(h,tmp/"protected.zip",key,shots)
            mixed(h,tmp/"protected.zip",key)
            if seven:
                subprocess.run([seven,"a","-tzip","-mem=AES256","-p"+key,"AES-256.zip","Readme.txt"],
                               cwd=tmp,check=True,stdout=subprocess.DEVNULL)
                locked(h,tmp/"AES-256.zip",key,False)
                mixed(h,tmp/"AES-256.zip",key)
        if target:
            apk(h,target,shots)
    finally:
        h.close()


if __name__=="__main__":
    parser=argparse.ArgumentParser()
    parser.add_argument("--program",type=Path,default=PROGRAM)
    parser.add_argument("--apk",type=Path)
    parser.add_argument("--arch",choices=["arm64","x86_64"])
    parser.add_argument("--shots",action="store_true")
    args=parser.parse_args()
    run(args.program,args.arch,args.apk,args.shots)
