"""Assemble a standalone, verified CC0 instrument bank for Noctave Atmos."""
from pathlib import Path
import json
import hashlib
import subprocess
import os
import numpy as np
import soundfile as sf
from scipy.signal import resample_poly
import io,zipfile,zlib,struct
def unpack(path,index):
    base = int(path.name.split("-")[0])
    raw = path.read_bytes()
    with zipfile.ZipFile(index) as z:
        entries = z.infolist()
        for item in entries:
            pos = item.header_offset-entries[0].header_offset-base
            if not (0 <= pos < len(raw)) or not item.filename.startswith(("Foley Textures/", "Ambient Sounds Pads/")) or not item.filename.endswith(".wav"):
                continue
            start = pos+30+sum(struct.unpack_from("<HH",raw,pos+26))
            if start+item.compress_size > len(raw):
                continue
            data = zlib.decompress(raw[start:start+item.compress_size],-15)
            if zlib.crc32(data) != item.CRC:
                raise ValueError(item.filename)
            yield item.filename,data


ROOT = Path(__file__).resolve().parents[1]
CACHE = ROOT / "target/atmos-source"
OUT = ROOT / "target/atmos-bank"
OUT.mkdir(exist_ok=True, parents=True)
CACHE.mkdir(exist_ok=True, parents=True)
files = json.loads(Path(__file__).with_name("atmos-sources.json").read_text())
paths = {}
for name, meta in files.items():
    path = CACHE / name
    if name.endswith(".pcm"):
        stem = path.stem
        local = ROOT / "target" / (stem.lower().replace(" ", "-")+"-bank") / name
        installed = (Path(os.getenv("ProgramFiles","C:/Program Files")) /
                     f"Noctave Lab/Plugins/Noctave {stem}.vst3/Contents/Resources" / name)
        path = next((p for p in [path,local,installed] if p.exists()),path)
    elif not path.exists():
        span = "5311913973-5314011124" if name=="index" else path.stem
        args = [] if name.endswith(".wav") else ["--range",span]
        subprocess.run(["curl.exe","-fsSL","--retry","2","--max-filesize","55000000",
                        *args,meta["url"],"-o",str(path)],check=True)
    with path.open("rb") as file:
        if hashlib.file_digest(file,"sha256").hexdigest()!=meta["sha"]:
            raise ValueError(f"Source mismatch: {name}")
    paths[name]=path

table,pcm,items,names = bytearray(),bytearray(),[],["Off"]
def add(label,description,audio,key,velocity=100,tune=1.,loop=(0,0),fixed=False):
    if label != names[-1]:
        if label in names:
            raise ValueError(label)
        names.append(label)
    x = audio.reshape(len(audio),-1).astype(float)
    if x.shape[1] not in (1,2) or not np.isfinite(x).all() or not 5000<len(x)<=705600:
        raise ValueError(description)
    x -= x.mean(axis=0)
    blocks = x[:len(x)//2205*2205].reshape(-1,2205*x.shape[1])
    strength = np.sqrt(np.mean(blocks**2,axis=1))
    if np.max(strength)<1e-6:
        raise ValueError("Empty audio")
    target = .065 if fixed else .155
    x *= min(.93/np.max(abs(x)), target/np.percentile(strength,90))
    x[:32] *= np.linspace(0,1,32)[:,None]
    x[-441:] *= np.linspace(1,0,441)[:,None]
    table.extend(struct.pack("<4BIIfII",len(names)-1,key,velocity,x.shape[1]-1+2*fixed,
                             len(pcm),len(x),tune,*loop))
    pcm.extend(np.rint(x*32767).astype("<i2").tobytes())
    items.append(dict(layer=label,source=description,key=key,frames=len(x),loop=loop))

def select(bank, choices):
    with paths[bank].open("rb") as f:
        _,rate,count=struct.unpack("<8sII",f.read(16))
        assert rate==44100
        rows=list(struct.iter_unpack("<4BIIfII",f.read(24*count)))
        for source,label in choices.items():
            takes=[row for row in rows if row[0]==source]
            roots=sorted({min(takes,key=lambda r:abs(r[1]-n))[1] for n in range(36,90,6)})
            for root in roots:
                _,_,v,flags,offset,frames,tune,start,end=min(
                    (r for r in takes if r[1]==root),key=lambda r:abs(r[2]-75))
                f.seek(16+24*count+offset)
                x=np.frombuffer(f.read(frames*(1+(flags&1))*2),"<i2").reshape(frames,-1)
                add(label,f"{bank}/{source}/{root}/{v}",x,root,tune=tune,loop=(start,end))

select("Ambient Keys.pcm",{1:"Celesta",2:"Kalimba",5:"Mbira",8:"Vibraphone",10:"Bowed Vibes",
    11:"Marimba",14:"Glockenspiel",15:"Tube Bells",16:"Hand Chimes",23:"Wine Glass",
    24:"Water Glass",25:"Concert Harp",26:"Folk Harp",27:"Dan Tranh",28:"Bow Psaltery",
    29:"Pluck Psaltery",34:"FM Piano",35:"Clavisynth",36:"Lute Keys"})
select("Strings.pcm",{1:"Solo Violin",4:"Violin Trem",5:"Solo Cello",7:"Cello Pizz",8:"Violins",
    11:"Strings Trem",12:"Violas",15:"Viola Trem",16:"Cellos",19:"Cello Trem",20:"Bass Bow",24:"Bass Trem"})
select("Winds.pcm",{1:"Flute",6:"Clarinet",8:"Oboe",11:"Bassoon",14:"Horn",16:"Veiled Horn",
    34:"Alto Recorder",40:"Bass Recorder",43:"Ocarina",53:"Harmonica",60:"Air Flute"})

def read(path):
    x,r=sf.read(path,always_2d=True)
    return resample_poly(x,44100,r,axis=0) if r!=44100 else x

for i in range(11):
    key=36+i*6
    source="NT5_Man3Quiet_"+("C" if i%2==0 else "F#")+str(1+i//2)+"_rr1.wav"
    x=read(paths[source])[:44100*6]
    spec=abs(np.fft.rfft(x[44100:176400].mean(axis=1),441000))
    correction=440*2**((key-69)/12)/(spec.argmax()/10)
    assert .95 < correction < 1.05
    add("Chapel Pipes",source,x,key,tune=correction,loop=(44100,220500))

# MIDI roots follow the published source keys. Minor soundscapes carry harmony.
labels={
703138:("Piano Mist",56),687088:("Water Pad",60),687085:("River Pad",60),
687078:("Fir Pad",60),687074:("Moss Pad",60),575035:("Blur Piano m",55),
574337:("Vocal Pad m",53),572580:("Guitar Fog m",53),572579:("Reverse I m",53),
572578:("Guitar Air m",59),572576:("Reverse II m",53),572573:("Voice LFO m",62),
572565:("Halo Pad m",62),570867:("Vocal Air m",62)}
foley={"forest-ambience-3":"Pine Grove","crunchy-forest-sounds-1":"Dry Leaves",
        "looping-rain-on-skylight-foley-texture":"Skylight","wooden-wick-candle-crackle-1":"Candle",
        "oregon-coast-ocean":"Oregon Surf","plane-flyby":"Flyover"}
def bed(label,desc,x,root=0):
    # Pick an energetic continuous region, avoiding silent intros and outros.
    n=min(len(x),44100*15)
    powers=np.cumsum(np.r_[0.,np.mean(x*x,axis=1)])
    p=np.argmax(powers[n:]-powers[:-n])
    cut=x[p:p+n].copy()
    cut[:1102]*=np.linspace(0.,1.,1102)[:,None]
    add(label,desc,cut,root or 60,loop=(8192,n-3000),fixed=not root)

for filename in sorted(paths):
    if not filename.endswith(".part"):
        continue
    for name,data in unpack(paths[filename],paths["index"]):
        number=int(Path(name).name.split("__")[0])
        if number in labels:
            label,root=labels[number]
        elif "solaris" in name:
            label,root="Solaris m",62
        else:
            label,root=foley[Path(name).stem.split("__")[-1]],0
        bed(label,name,read(io.BytesIO(data)),root)

for name,label in [("rain-soft","Soft Rain"),("water-stream","Stream"),("water-river","Rapids"),
                   ("wind-breeze","Breeze"),("nature-forest-day","Day Forest"),("home-air-conditioner","Room Air")]:
    bed(label,name,read(paths[name+".wav"]))

if len(pcm)+len(table)+16>320*1024**2:
    raise ValueError(len(pcm))
(OUT/"Atmos.pcm").write_bytes(struct.pack("<8sII",b"NCTATM01",44100,len(items))+table+pcm)
(OUT/"atmos-bank.json").write_text(json.dumps(dict(sources=files,names=names,recordings=items),indent=2))
print(len(names)-1,"layers",len(items),"zones",len(pcm),"bytes")
