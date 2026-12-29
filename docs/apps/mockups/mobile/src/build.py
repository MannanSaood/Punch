"""Build the self-contained mockups. Run: python build.py"""
import base64, json, pathlib
src = pathlib.Path(__file__).parent
out = src.parent
read = lambda name: (src / name).read_text(encoding="utf-8")
def face(family, file, weight):
    data = base64.b64encode((src / "fonts" / file).read_bytes()).decode()
    return f"@font-face{{font-family:'{family}';font-weight:{weight};src:url(data:font/woff;base64,{data}) format('woff')}}"
fonts = "\n".join([face("Cinzel", "cinzel.woff", "400 900"),
                   face("Courier Prime", "courier-prime.woff", 400),
                   face("Courier Prime", "courier-prime-bold.woff", 700)])
licence = "<!-- Fonts: Cinzel and Courier Prime, SIL Open Font License 1.1. Licence texts: src/fonts -->"
def page(title, css, js, body=""):
    return (f"<!doctype html>\n<html lang=\"en\">\n<head>\n<meta charset=\"utf-8\">\n"
            f"<meta name=\"viewport\" content=\"width=device-width,initial-scale=1\">\n<title>{title}</title>\n{licence}\n"
            f"<style>\n{fonts}\n{css}</style>\n</head>\n<body>\n{body}<script>\n{js}</script>\n</body>\n</html>\n")
parts = {}
for name, title in (("m1", "M1 Two actions"), ("m2", "M2 Devices first"), ("m3", "M3 Console")):
    html = page(f"Punch for Android: {title}", read("base.css") + read(f"{name}.css"),
                f"const MOCK={{id:'{name}',title:'{title}'}};\n" + read("screens.js") + read("base.js") + read(f"{name}.js") + "\nstart();\n")
    parts[name] = html.replace(fonts, "/*FONTS*/")  # the comparison page holds the fonts once
    (out / f"{name}.html").write_text(html, encoding="utf-8", newline="\n")
(out / "index.html").write_text(page("Punch for Android: three mockups", read("index.css"),
    "const FONTS=" + json.dumps(fonts) + ";\nconst MOCKS=" + json.dumps(parts).replace("</", "<\\/").replace("<!--", "<\\!--") + ";\n" + read("screens.js") + read("index.js"), read("index.body.html")), encoding="utf-8", newline="\n")
for f in sorted(out.glob("*.html")):
    print(f.name, f.stat().st_size // 1024, "KB")
