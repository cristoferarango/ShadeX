import re, statistics
from collections import defaultdict

path = r"C:\Users\ARANGO INTERNATIONAL\Desktop\larp-v1.3.0-rc.1-windows-FULL\Larp\logs\hitch.log"
lines = open(path, encoding="utf-8", errors="replace").read().splitlines()
rows = []
for l in lines:
    m = re.match(r"\+(\d+\.\d+) hitch #(\d+) since the last line \(its longest ([\d.]+) ms\): the frame took ([\d.]+) ms, the one before it ([\d.]+) ms", l)
    if m:
        rows.append((float(m.group(1)), l))

# the fc45595 run: last ~2700 s
end = rows[-1][0]
start = end - 2700
s = [r for r in rows if r[0] >= start]
print("hitches in last 45 min:", len(s), "span", s[0][0], s[-1][0], "dur_min", round((s[-1][0]-s[0][0])/60,1))

def num(pat, l, default=0.0):
    m = re.search(pat, l)
    return float(m.group(1)) if m else default

took = [num(r"the frame took ([\d.]+) ms", l) for _, l in s]
before = [num(r"the one before it ([\d.]+) ms", l) for _, l in s]
present = [num(r"([\d.]+) ms of it in our present call", l) for _, l in s]
outside = [num(r"and ([\d.]+) ms outside it", l) for _, l in s]
card = [num(r"waiting for the card ([\d.]+) ms", l) for _, l in s]
pipe = [num(r"a pipeline being made ([\d.]+) ms", l) for _, l in s]
prep = [num(r"preparing submissions ([\d.]+) ms", l) for _, l in s]
fill = [num(r"([\d.]+) ms filling them", l) for _, l in s]
faults = [num(r"took (\d+) faults", l) for _, l in s]
vram = [num(r"the card's own memory in use (\d+) MB", l) for _, l in s]
budget = [num(r"of a budget of (\d+) MB", l) for _, l in s]
copy = [num(r"([\d.]+) ms making and submitting the copy of the picture", l) for _, l in s]
gen = [num(r"([\d.]+) ms generating frames", l) for _, l in s]
swap = [num(r"([\d.]+) ms in the swap chain's own Present call", l) for _, l in s]
reads = [num(r"the process read ([\d.]+) MB", l) for _, l in s]
cores = [num(r"together ([\d.]+) ms \(([\d.]+) cores", l) for _, l in s] if False else []

def stats(name, vals):
    vs = sorted(vals)
    n = len(vs)
    print(f"{name:10s} n={n:4d} med={statistics.median(vals):7.1f} p75={vs[int(n*.75)]:7.1f} p90={vs[int(n*.9)]:7.1f} p99={vs[min(n-1,int(n*.99))]:7.1f} max={max(vals):8.1f} sum={sum(vals):9.1f}")

print("\n=== SUMMARY fc45595 run ===")
for name, vals in [("took", took), ("before", before), ("present", present), ("outside", outside), ("cardwait", card), ("pipe", pipe), ("prep", prep), ("fill", fill), ("faults", faults), ("vram", vram), ("budget", budget), ("copy", copy), ("gen", gen), ("swap", swap), ("readMB", reads)]:
    stats(name, vals)

print("\n=== buckets took ms ===")
for lo, hi in [(60, 70), (70, 80), (80, 100), (100, 150), (150, 300), (300, 1000), (1000, 1e9)]:
    c = sum(1 for v in took if lo <= v < hi)
    print(f"{lo:4d}-{hi if hi < 1e8 else 99999:5d}: {c}")

print("\n=== per-minute mean/max/count (minutes with >=1) ===")
per = defaultdict(list)
base = s[0][0]
for t, l in s:
    per[int((t - base) // 60)].append(num(r"the frame took ([\d.]+) ms", l))
for k in sorted(per):
    v = per[k]
    print(f"min {k:2d}: n={len(v):3d} max={max(v):7.1f} med={statistics.median(v):6.1f}")

print("\n=== worst 15 ===")
for t, l in sorted(s, key=lambda x: -num(r"the frame took ([\d.]+) ms", x[1]))[:15]:
    vals = [
        num(r"the frame took ([\d.]+) ms", l),
        num(r"([\d.]+) ms of it in our present call", l),
        num(r"waiting for the card ([\d.]+) ms", l),
        num(r"a pipeline being made ([\d.]+) ms", l),
        num(r"([\d.]+) ms filling them", l),
        num(r"([\d.]+) ms making and submitting the copy", l),
        num(r"([\d.]+) ms generating frames", l),
        num(r"took (\d+) faults", l),
        num(r"the card's own memory in use (\d+) MB", l),
        num(r"of a budget of (\d+) MB", l),
        num(r"the process read ([\d.]+) MB", l),
    ]
    print(f"t={t - base:6.1f}s took={vals[0]:6.1f} present={vals[1]:5.1f} card={vals[2]:5.1f} pipe={vals[3]:5.1f} fill={vals[4]:5.1f} copy={vals[5]:5.1f} gen={vals[6]:5.1f} faults={int(vals[7]):7d} vram={int(vals[8])}/{int(vals[9])} read={vals[10]:5.1f}MB")
