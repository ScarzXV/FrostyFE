"""Draws the plugin's icons, writes its manifest and packs it. Run after changing anything here."""
import json, os, re, zipfile
here = os.path.dirname(os.path.abspath(__file__))
name = "com.frostyfe.deck.sdPlugin"
root = os.path.join(here, name)
version = open(os.path.join(here, "version.txt")).read().strip()
paths = dict(re.findall(r'(\w+): "(M[^"]+)"', open(os.path.join(root, "bin", "plugin.js"), encoding="utf8").read()))
def save(rel, svg):
    with open(os.path.join(root, "img", rel), "w", encoding="utf8", newline="\n") as f: f.write(svg)
def line(path, size, color="#ffffff", w=1.7, scale=None, extra=""):
    k = scale or size / 24; o = (size - 24 * k) / 2
    return f'<svg xmlns="http://www.w3.org/2000/svg" width="{size}" height="{size}" viewBox="0 0 {size} {size}">{extra}<g transform="translate({o} {o}) scale({k})"><path d="{path}" fill="none" stroke="{color}" stroke-width="{w}" stroke-linecap="round" stroke-linejoin="round"/></g></svg>'
back = lambda s: f'<defs><linearGradient id="b" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#2a3450"/><stop offset="1" stop-color="#10141f"/></linearGradient></defs><rect width="{s}" height="{s}" fill="url(#b)"/>'
ACTIONS = [
    ("smart", "Smart key", "frost", "Fills itself in for your Stream Deck. Put one on every key", True),
    ("open", "Open a page", "start", "Games, Apps, Search, Files, Tasks, the mixer or Settings", False),
    ("game", "Game", "games", "Plays one of your games, with its cover and hours", False),
    ("media", "Now playing", "note", "Cover, song and artist. Press to play or pause", True),
    ("volume", "Volume", "vol", "Any app, everything or your microphone", True),
    ("stat", "PC stats", "cpu", "CPU, graphics, memory or download speed, live", True),
    ("do", "Quick action", "cleanup", "Clean up, Surprise me, sound output, lock or sleep", False),
]
acts = []
for id, title, ico, tip, dial in ACTIONS:
    save(f"{id}.svg", line(paths[ico], 20))
    save(f"{id}-key.svg", line(paths[ico], 144, "#a9d8ff", scale=3, extra=back(144)))
    a = {"Name": title, "UUID": f"com.frostyfe.deck.{id}", "Icon": f"img/{id}", "Tooltip": tip, "PropertyInspectorPath": "ui/key.html", "Controllers": ["Keypad"] + (["Encoder"] if dial else []),
         "States": [{"Image": f"img/{id}-key", "ShowTitle": False}], "SupportedInMultiActions": id in ("open", "do", "media", "volume", "game"), "DisableAutomaticStates": True, "UserTitleEnabled": False}
    if dial:
        a["Encoder"] = {"layout": "$B1", "Icon": f"img/{id}", "TriggerDescription": {"Rotate": "Volume", "Push": "Tasks" if id == "stat" else "Play or pause" if id == "media" else "Mute", "Touch": "Open the mixer"}}
    acts.append(a)
save("group.svg", line(paths["frost"], 28))
m = {"$schema": "https://schemas.elgato.com/streamdeck/plugins/manifest.json", "Name": "FrostyFE", "UUID": "com.frostyfe.deck", "Version": version, "Author": "Scarz", "Description": "Your games, music, volumes and PC stats from Frosty, on your Stream Deck.",
     "Category": "FrostyFE", "CategoryIcon": "img/group", "Icon": "img/plugin", "CodePath": "bin/plugin.js", "URL": "https://github.com/ScarzXV/FrostyFE", "SDKVersion": 2, "Software": {"MinimumVersion": "6.5"}, "OS": [{"Platform": "windows", "MinimumVersion": "10"}],
     "Nodejs": {"Version": "20"}, "Actions": acts}
json.dump(m, open(os.path.join(root, "manifest.json"), "w", encoding="utf8", newline="\n"), indent=2)
out = os.path.join(here, "FrostyFE.streamDeckPlugin")
with zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as z:
    for d, _, fs in sorted(os.walk(root)):
        for f in sorted(fs):
            p = os.path.join(d, f)
            i = zipfile.ZipInfo(os.path.relpath(p, here).replace(os.sep, "/"), (2026, 1, 1, 0, 0, 0)); i.compress_type = zipfile.ZIP_DEFLATED
            z.writestr(i, open(p, "rb").read())
print(os.path.getsize(out), "bytes")
