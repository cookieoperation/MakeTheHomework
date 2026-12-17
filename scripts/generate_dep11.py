#!/usr/bin/env python3
import subprocess, sys, os, tempfile

meta_path, out_path = sys.argv[1], sys.argv[2]

# Prefer appstreamcli for correct DEP-11 structure, then inject Package field.
try:
    with tempfile.NamedTemporaryFile('w+', delete=False, suffix='.yml') as tmp:
        tmp_path = tmp.name
    subprocess.check_call(['appstreamcli', 'convert', '--format=yaml', meta_path, tmp_path])
    data = open(tmp_path).read()
    os.unlink(tmp_path)
    # Ensure Package field exists (required for APT dep11)
    if '\nPackage:' not in data:
        data = data.replace('\nID: com.flynn.MakeTheHomeWork\n', '\nID: com.flynn.MakeTheHomeWork\nPackage: makethehomework\n', 1)
    # Ensure icon references a cached name PackageKit/GS can resolve from dep11 icons
    if '\nIcon:\n' not in data:
        data = data.replace('\nProvides:\n', '\nIcon:\n  cached:\n  - name: com.flynn.MakeTheHomeWork.png\n    width: 64\n    height: 64\nProvides:\n', 1)
    with open(out_path, 'w') as f:
        f.write(data)
    print('wrote', out_path)
except Exception as e:
    # Fallback: minimal manual output
    import xml.etree.ElementTree as ET
    tree = ET.parse(meta_path)
    root = tree.getroot()
    def txt(tag):
        el = root.find(tag)
        return (el.text or '').strip() if el is not None and el.text else ''
    desc = root.find('description')
    desc_text = ''
    if desc is not None:
        parts = []
        for p in desc.findall('p'):
            if p.text: parts.append(p.text.strip())
        ul = desc.find('ul')
        if ul is not None:
            for li in ul.findall('li'):
                if li.text: parts.append('- ' + li.text.strip())
        desc_text = "\n".join(parts)
    screens = []
    for s in root.findall('.//screenshots/screenshot'):
        img = s.find('image'); cap = s.find('caption')
        if img is not None and img.text:
            entry = {"default": s.get('type') == 'default', "source-image": {"url": img.text.strip()}}
            if cap is not None and cap.text: entry['caption'] = {"C": cap.text.strip()}
            screens.append(entry)
    doc = {
        "Type": "desktop-application",
        "ID": txt('id'),
        "Package": "makethehomework",
        "Name": {"C": txt('name')},
        "Summary": {"C": txt('summary')},
        "Description": {"C": desc_text},
        "ProjectLicense": txt('project_license'),
        "Icon": {"cached": [{"name": "com.flynn.MakeTheHomeWork.png", "width": 64, "height": 64}]},
        "Url": {u.get('type'): (u.text or '').strip() for u in root.findall('url')},
        "Screenshots": screens,
        "Provides": {"binaries": ["makethehomework"]},
    }
    # very small YAML emitter
    def y(v, indent=0):
        sp='  '*indent
        if isinstance(v, dict):
            lines=[]
            for k,val in v.items():
                if isinstance(val,(dict,list)):
                    lines.append(f"{sp}{k}:"); lines.append(y(val,indent+1))
                else:
                    if isinstance(val,bool): sv='true' if val else 'false'
                    elif isinstance(val,(int,float)): sv=str(val)
                    elif val is None: sv='null'
                    else:
                        s=str(val)
                        sv='"'+s.replace('\\','\\\\').replace('"','\\"').replace('\n','\\n')+'"' if any(c in s for c in [':','\n','"',"'",'#']) or s=='' else s
                    lines.append(f"{sp}{k}: {sv}")
            return "\n".join(lines)
        if isinstance(v,list):
            lines=[]
            for item in v:
                if isinstance(item,dict):
                    first=True
                    for k,val in item.items():
                        prefix=f"{sp}- " if first else f"{sp}  "; first=False
                        if isinstance(val,(dict,list)):
                            lines.append(f"{prefix}{k}:"); lines.append(y(val,indent+2))
                        else:
                            if isinstance(val,bool): sv='true' if val else 'false'
                            elif isinstance(val,(int,float)): sv=str(val)
                            else:
                                s=str(val)
                                sv='"'+s.replace('\\','\\\\').replace('"','\\"').replace('\n','\\n')+'"' if any(c in s for c in [':','\n','"',"'",'#']) or s=='' else s
                            lines.append(f"{prefix}{k}: {sv}")
                else:
                    lines.append(f"{sp}- {item}")
            return "\n".join(lines)
        return f"{sp}{v}"
    with open(out_path,'w') as f:
        f.write('---\nFile: DEP-11\nVersion: \"1.0\"\n---\n'+y(doc)+"\n")
    print('wrote (fallback)', out_path)
