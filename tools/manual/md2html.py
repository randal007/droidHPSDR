#!/usr/bin/env python3
"""Makes one HTML page of a Markdown manual, for make-pdf.sh.  md2html.py FILE.md KIND VERSION > page.html"""
import pathlib
import re
import sys

import markdown

REPO = "https://github.com/randal007/droidHPSDR"

src, kind, version = pathlib.Path(sys.argv[1]).resolve(), sys.argv[2], sys.argv[3]
here = pathlib.Path(__file__).resolve().parent
body = markdown.markdown(src.read_text(encoding="utf-8"), extensions=["tables", "fenced_code", "sane_lists", "toc"])

# a picture with a line in italics under it: a figure with a caption
body = re.sub(r"<p>(<img [^>]*>)\s*<em>(.*?)</em></p>", r"<figure>\1<figcaption>\2</figcaption></figure>", body, flags=re.S)
# links to the other document go to the web page of this version
body = re.sub(r'href="(\w+\.md)', rf'href="{REPO}/blob/v{version}/docs/\1', body)

missing = [i for i in re.findall(r'<img [^>]*src="([^"]+)"', body) if not (src.parent / i).is_file()]
anchors = set(re.findall(r'id="([^"]+)"', body))
missing += [f"#{a}" for a in re.findall(r'href="#([^"]+)"', body) if a not in anchors]
if missing:
    sys.exit(f"{src.name}: not there: {', '.join(missing)}")

body = re.sub(r'(<img [^>]*src=")', rf'\g<1>{src.parent.as_uri()}/', body)
title = re.search(r"<h1[^>]*>(.*?)</h1>", body).group(1)
css = (here / "manual.css").read_text(encoding="utf-8").replace("1.0-alpha1", version)
print(f'<!DOCTYPE html><html lang="en"><head><meta charset="utf-8"><title>{title}</title>'
      f'<style>{css}</style></head><body class="{kind}">{body}</body></html>')
