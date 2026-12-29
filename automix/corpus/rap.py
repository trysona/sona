"""Rap au tempo fixe sous une voix forte et libre (trap, drill, jersey, afro, cloud, boom bap), le cas où la lecture du tempo se trompait.

    python automix/corpus/rap.py dossier/ [niveaux de voix en dB, 2,7]
    …/automix analyze sur chaque titre, vers analyses/
    python automix/corpus/rap.py dossier/ --verifie analyses/
"""
import glob, io, json, os, subprocess, sys
import numpy as np, soundfile as sf, generate as G
from concurrent.futures import ProcessPoolExecutor
SR=44100
T="""J'ai grandi dans le quartier la nuit je fais mes affaires et je pense à ma mère|on roule dans la ville toute la nuit les vitres teintées personne nous voit|t'as parlé sur nous maintenant tu regrettes on oublie pas les visages|j'suis dans le studio jusqu'au matin mon équipe est là depuis le début|la vie va trop vite j'ai pas vu les années passer je compte sur personne|elle m'appelle encore je réponds plus j'ai la tête ailleurs""".split("|")
def speech(rng,secs):
    out=np.zeros(int(secs*SR)); p=0
    while p<len(out):
        t=T[rng.integers(len(T))]; w=subprocess.run(["espeak-ng","-v","fr","-s",str(int(rng.integers(190,300))),"-p",str(int(rng.integers(20,55))),"--stdout",t],capture_output=True).stdout
        x,s=sf.read(io.BytesIO(w)); x=np.interp(np.arange(0,len(x),s/SR),np.arange(len(x)),x); x=x[int(.05*SR):-int(.2*SR)]
        n=min(len(x),len(out)-p); out[p:p+n]+=x[:n]; p+=n+int(rng.uniform(0,.35)*SR)
    return out
K={"trap":dict(b=[(134,154)],k=[0,1.5,3.5],k2=[.5,2.5],s=[2],h=.5),"drill":dict(b=[(138,146)],k=[0,1.5],k2=[.5,2.5],s=[2],s2=[3],h=0),"jersey":dict(b=[(135,150)],k=[0,1,2,2.75,3.5],s=[1,3],h=.5),"afro":dict(b=[(98,122)],k=[0,1,2,3],s=[.75,1.5,2.75,3.5],h=.5),"cloud":dict(b=[(110,130)],k=[0,2.5],s=[],h=0),"boom":dict(b=[(86,102)],k=[0,1.75,2.5],s=[1,3],h=.5)}
def make(a):
    out,name,kind,seed,vg=a; rng=np.random.default_rng(seed); np.random.seed(seed); k=K[kind]; bpm=round(rng.uniform(*k["b"][0]),2); B=60/bpm; bars=int(110/(4*B)); off=.4; n=int((off+bars*4*B+2)*SR); m=np.zeros(n)
    def add(x,t,g):
        i=int(t*SR); 
        if i<0 or i>=n: return
        x=x[:n-i]; m[i:i+len(x)]+=x*g
    root=int(rng.integers(45,57)); ch=[0,-4,3,-2]; swing=rng.uniform(0,.04) if kind in("trap","boom") else 0
    for b in range(bars):
        t0=off+b*4*B; drums=not(b<4 or (b%16)in(14,15) and kind!='jersey' or b>=bars-3) ; r=root+ch[b%4]
        for j,q in enumerate(np.arange(0,4,.5 if kind!="cloud" else 1)):
            add(G.pluck(G.note(r+[0,7,12,3,7,12,15,12][j%8]),int(.8*SR)),t0+q*B+rng.normal(0,.006),.16)
        if not drums: continue
        for q in (k["k2"] if b%2 and "k2" in k else k["k"]):
            if rng.random()<.88: add(G.kick(),t0+q*B,.5); x=np.sin(2*np.pi*G.note(r-12)*np.arange(int(.5*SR))/SR)*np.exp(-np.arange(int(.5*SR))/SR/.35); add(x,t0+q*B,.35)
        for q in (k["s2"] if b%2 and "s2" in k else k["s"]): add(G.snare(),t0+q*B,.3)
        if k["h"]:
            q=0; i=0
            while q<4: 
                add(G.hat(),t0+(q+(swing if i%2 else 0))*B,.5)
                if kind=="trap" and rng.random()<.12:
                    for z in range(1,3): add(G.hat(),t0+(q+z*k["h"]/3)*B,.35)
                q+=k["h"]; i+=1
        elif kind=="drill":
            for q in(0,1.5,3) if b%2==0 else (.5,2,3.5): add(G.hat(),t0+q*B,.5)
    v=speech(rng,n/SR); v/=np.sqrt(np.mean(v**2)); v*=np.sqrt(np.mean(m**2))*10**(vg/20); on=int(8*4*B*SR); v[:on//2]=0; v[-int(2*4*B*SR):]=0; x=np.tanh((m+v)*2.2/np.max(np.abs(m+v))*1.2)*.9
    sf.write(f"{out}/{name}.wav",np.stack([x,x],1).astype(np.float32),SR); json.dump(dict(bpm=bpm,offset=off,bars=bars,voice=vg),open(f"{out}/{name}.truth.json","w"))
def check(folder,done):
    score={}
    for t in sorted(glob.glob(folder+"/*.truth.json")):
        name=os.path.basename(t)[:-11]; T=json.load(open(t)); a=json.load(open(f"{done}/{name}.json")); b=np.array(a["beats"]); B=60/T["bpm"]; r=a["bpm"]/T["bpm"]
        per=B/max(1,round(r)); e=abs(np.median((b-T["offset"]+per/2)%per-per/2))*1000; usable=a["tempoConfidence"]>=.5; right=min(abs(r-1),abs(r-2),abs(r-.5))<.01 and e<25
        s=score.setdefault(T["voice"],[0,0,0]); s[0]+=1; s[1]+=usable and right; s[2]+=usable and not right
        if not(usable and right): print(name,f"{a['bpm']:.1f} pour {T['bpm']}, confiance {a['tempoConfidence']}, écart {e:.0f} ms")
    for v,(n,ok,bad) in sorted(score.items()): print(f"voix {v:+d} dB : {ok}/{n} calables, {bad} faux")
if __name__=="__main__":
    out=sys.argv[1]
    if "--verifie" in sys.argv: check(out,sys.argv[-1]); sys.exit()
    os.makedirs(out,exist_ok=True); V=[int(v) for v in (sys.argv[2] if len(sys.argv)>2 else "2,7").split(",")]
    J=[(out,f"{k}{i}_{g}",k,100*i+7*j+3,g) for j,k in enumerate(K) for i in(3,4,5) for g in V]
    with ProcessPoolExecutor() as ex: list(ex.map(make,J))
    print(len(J),"titres")
