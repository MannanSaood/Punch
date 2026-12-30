"""Makes the fonts of the apps and the dashboard from the ones of Google Fonts.
Only needed to change them; the results are in the repository.

    python -m pip install fonttools==4.56.0 brotli==1.2.1
    python build.py <folder with flex.ttf and code.ttf>

Both come from https://github.com/google/fonts at commit
fa826bb2a3e26df8c1bee99351fc0d039aeed7d2, folder ofl:

    flex.ttf  googlesansflex/GoogleSansFlex[ROND,opsz,slnt,wdth,wght].ttf, v5.000
    code.ttf  googlesanscode/GoogleSansCode[wght].ttf, v6.001

The license (OFL 1.1) allows changed files and reserves no name. "Google Sans"
is a trademark, though, so what is changed here has names of its own.
"""

import hashlib
import io
import sys
from pathlib import Path

from fontTools.subset import Options, Subsetter
from fontTools.ttLib import TTFont
from fontTools.varLib.instancer import instantiateVariableFont

FONTS = {
    "flex": dict(
        name="Punch Sans",
        sha="a9ac770798857d5e8ac593ced42b22e40a7c08cec98319f92b0eccc2783a77ba",
        # Round ends everywhere, so roundness is no axis any more.
        axes=dict(ROND=100, opsz=18, slnt=0, wdth=100, wght=(400, 400, 800)),
        features=["ccmp", "kern", "liga", "locl", "mark", "mkmk", "tnum"],
    ),
    "code": dict(
        name="Punch Code",
        sha="c9649573afcd966f61096b1e9c3c3115e7b54315ca2adf9839c6f8b17d5f8e1f",
        axes=dict(wght=(400, 400, 700)),
        features=["ccmp", "locl", "mark", "mkmk"],
    ),
}

here = Path(__file__).resolve().parent
FOLDERS = [here, here.parents[4] / "dashboard" / "src" / "fonts"]
for source, it in FONTS.items():
    data = Path(sys.argv[1], f"{source}.ttf").read_bytes()
    if hashlib.sha256(data).hexdigest() != it["sha"]:
        sys.exit(f"{source}.ttf is not the file that this was written for")
    font = TTFont(Path(sys.argv[1], f"{source}.ttf"), recalcTimestamp=False)
    # Without symbols of its own, which could be somebody's sign.
    letters = {it for it in font.getBestCmap() if not 0xE000 <= it <= 0xF8FF}
    font = instantiateVariableFont(font, it["axes"])
    # Written and read once, because the subsetter expects every letter to vary.
    whole = io.BytesIO()
    font.save(whole)
    font = TTFont(whole, recalcTimestamp=False)

    options = Options()
    options.layout_features = it["features"]
    options.name_IDs = [0, 1, 2, 3, 4, 5, 6, 13, 14]
    options.hinting = False
    subsetter = Subsetter(options)
    subsetter.populate(unicodes=letters)
    subsetter.subset(font)

    plain = it["name"].replace(" ", "")
    for number, text in {1: it["name"], 3: f"{plain}, from {source}.ttf", 4: it["name"], 6: plain}.items():
        font["name"].setName(text, number, 3, 1, 0x409)
    font.flavor = "woff2"
    for folder in FOLDERS:
        file = folder / f"{plain}.woff2"
        font.save(file)
    print(file.name, len(data), "->", file.stat().st_size)
