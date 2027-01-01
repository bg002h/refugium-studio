#!/usr/bin/env python3
"""Walk every screen of the app in a Studio project, on a hidden display.

  scripts/studio-walk.py APP SCREENS.json OUT_DIR [SCREEN-ID ..]

APP is a built mr-studio-app (studio.sh leaves it in its build directory, under
app/debug); SCREENS.json is what `studio.sh cli --json screens` prints. Run it
with DISPLAY naming a hidden display, never a real one (it refuses :0).
Writes OUT_DIR/walk.json (the words on each screen and the elements that show
them, for `mr-studio warnings`), a picture of each screen when `import` is
there, and prints each text a first click does not pick.
"""
import json, os, queue, shutil, subprocess, sys, tempfile, threading, time

if len(sys.argv) < 4:
    sys.exit(__doc__)
app, screens, out = sys.argv[1:4]
only = sys.argv[4:]
if os.environ.get("DISPLAY", ":0").split(".")[0] in ("", ":0", ":1"):
    sys.exit("Give it a hidden display.")
os.makedirs(out, exist_ok=True)
home = tempfile.mkdtemp(prefix="home-", dir=out)
env = dict(os.environ, HOME=home, SLINT_LIVE_PREVIEW="1")
for k in ("CONFIG", "DATA", "STATE", "CACHE"):
    env[f"XDG_{k}_HOME"] = os.path.join(home, k.lower())
env.pop("WAYLAND_DISPLAY", None)
log = open(os.path.join(out, "app.log"), "w")
p = subprocess.Popen([app], env=env, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                     stderr=log, text=True)
said = queue.Queue()
threading.Thread(target=lambda: [said.put(json.loads(l)) for l in p.stdout], daemon=True).start()


def ask(ev, timeout=60, **cmd):
    if cmd:
        p.stdin.write(json.dumps(cmd) + "\n")
        p.stdin.flush()
    end = time.time() + timeout
    while True:
        v = said.get(timeout=max(0.1, end - time.time()))
        if v["ev"] == ev:
            return v


ask("ready")
walk, missed, texts = {}, 0, 0
for s in json.load(open(screens)):
    if only and s["id"] not in only:
        continue
    r = ask("shown", cmd="go", id=s["id"], route=s["route"],
            needs=s["needs"])
    if r.get("problem"):
        print(f"{s['id']}: {r['problem']}")
    t = ask("texts", cmd="texts")["texts"]
    walk[s["id"]] = t
    if shutil.which("import"):
        subprocess.run(["import", "-window", "root", os.path.join(out, s["id"].replace("/", "_") + ".png")])
    for x in t:
        l, o, w, h = x["rect"]
        # On the words themselves: the box of a text can be wider.
        at = (l + min(w / 2, 12), o + min(h / 2, 9))
        if not (0 <= at[0] < 1240 and 0 <= at[1] < 640):
            continue
        texts += 1
        hit = ask("hit", cmd="hit", x=at[0], y=at[1], drop=True)
        seen = [y["text"] for y in hit["texts"]]
        if x["text"] not in seen:
            missed += 1
            c = hit["chain"]
            print(f"MISS {s['id']} | {x['text'][:60]!r} at {at[0]:.0f},{at[1]:.0f} picks "
                  f"{c[hit['pick']]['address'] if c else 'nothing'} with {str(seen)[:60]}")
        elif len(seen) > 2:
            print(f"BIG {s['id']} | {x['text'][:60]!r} picks {hit['chain'][hit['pick']]['address']} with {len(seen)} texts")
json.dump(walk, open(os.path.join(out, "walk.json"), "w"), indent=1)
print(f"{len(walk)} screens, {texts} texts, {missed} not picked by a first click")
p.stdin.write('{"cmd":"quit"}\n')
p.stdin.flush()
p.wait(20)
shutil.rmtree(home, ignore_errors=True)
