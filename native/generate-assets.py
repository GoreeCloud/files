#!/usr/bin/env python3
"""Reproduce the Qt token adapter and glyphs from pinned GC UI Stable assets."""
from pathlib import Path
import re, xml.etree.ElementTree as ET
root=Path(__file__).resolve().parent.parent
vendor=root/"web/vendor/gc-ui"
css=(vendor/"tokens.css").read_text()
blocks=css.split("}")
def roles(selector):
    for block in blocks:
        if block.strip().startswith(selector):
            return dict(re.findall(r"--gc-([\w-]+):\s*([^;]+);",block))
    raise ValueError(selector)
base=roles("/* Generated")
dark=roles(':root[data-gc-theme="dark"],')
ember=roles(':root[data-gc-accent="ember"],')
dark_ember=roles(':root[data-gc-theme="dark"][data-gc-accent="ember"],')
light={**base,**ember}; night={**base,**dark,**dark_ember}
colors={"canvas":"canvas","surface":"surface","tonal":"surface-tonal","text":"text","soft":"text-soft","outlineSoft":"outline-soft","brand":"brand","container":"brand-container"}
dims={"radiusSm":"radius-sm","radiusMd":"radius-md","space1":"space-1","space2":"space-2","space3":"space-3","space4":"space-4","control":"control-min"}
qml=["// Generated from exact vendored GC UI Stable 1.0.0 assets; do not edit.","import QtQuick","QtObject {","    property bool dark: false"]
for name,key in colors.items():
    qml.append(f'    readonly property color {name}: dark ? "{night[key]}" : "{light[key]}"')
for name,key in dims.items():
    qml.append(f"    readonly property int {name}: {int(base[key].removesuffix('px'))}")
for name,key in {"support":"type-support","section":"type-section"}.items():
    qml.append(f"    readonly property int {name}: {round(float(base[key].removesuffix('rem'))*16)}")
qml.append("}")
(root/"native/GcTokens.qml").write_text("\n".join(qml)+"\n")
ns="http://www.w3.org/2000/svg"
ET.register_namespace("",ns)
sprite=ET.parse(vendor/"gc-icons.svg").getroot()
icons=root/"native/icons";icons.mkdir(exist_ok=True)
for name in ["folder","file"]:
    for mode,palette in [("light",light),("dark",night)]:
        symbol=next(e for e in sprite if e.get("id")=="gc-icon-"+name)
        attrib={k:(palette["brand"] if v=="currentColor" else v) for k,v in symbol.attrib.items() if k!="id"}
        svg=ET.Element("{"+ns+"}svg",attrib)
        for child in symbol:svg.append(child)
        ET.ElementTree(svg).write(icons/f"{name}-{mode}.svg",encoding="unicode")
