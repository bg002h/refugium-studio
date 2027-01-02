#!/usr/bin/env python3
"""Pull every inline <svg> out of a rendered board, with computed colours written onto the elements
(so no CSS, variables or currentColor are needed). harvest(html_path) -> list of dicts."""
import json, os, re, subprocess, sys, html
from pathlib import Path
import os as _env
LIB_CACHE = Path(_env.environ.get("XDG_CACHE_HOME") or Path.home() / ".cache") / "refugium-studio/library"
LIB_CACHE.mkdir(parents=True, exist_ok=True)

JS = r"""
<script>
window.addEventListener('load', function(){ setTimeout(function(){
 var props=['fill','fill-opacity','stroke','stroke-width','stroke-opacity','stroke-dasharray','stroke-dashoffset','stroke-linecap','stroke-linejoin','opacity','font-family','font-size','font-weight','letter-spacing','text-anchor','stop-color','stop-opacity'];
 var out=[]; var all=document.querySelectorAll('svg');
 all.forEach(function(s,i){
  if(s.parentElement.closest('svg')) return;
  var r=s.getBoundingClientRect(); var c=s.cloneNode(true);
  var o=[s].concat(Array.prototype.slice.call(s.querySelectorAll('*'))); var k=[c].concat(Array.prototype.slice.call(c.querySelectorAll('*')));
  for(var j=0;j<o.length;j++){ var cs=getComputedStyle(o[j]); var tag=o[j].tagName.toLowerCase();
   if(['defs','title','desc','lineargradient','radialgradient','clippath','mask','marker','symbol'].indexOf(tag)>=0 && tag!=='stop'){ k[j].removeAttribute('style'); k[j].removeAttribute('class'); continue;}
   if(tag==='svg'){ k[j].removeAttribute('style'); k[j].removeAttribute('class'); continue; }
   props.forEach(function(p){ if(tag!=='stop' && (p==='stop-color'||p==='stop-opacity')) return; if(tag==='stop' && p!=='stop-color'&&p!=='stop-opacity') return;
     if((p.indexOf('font')==0||p==='letter-spacing'||p==='text-anchor') && ['text','tspan'].indexOf(tag)<0) return;
     k[j].setAttribute(p, cs.getPropertyValue(p)); });
   if(cs.display==='none') k[j].setAttribute('display','none');
   k[j].removeAttribute('style'); k[j].removeAttribute('class');
  }
  var par=s.parentElement, t=''; for(var q=par,n=0;q&&n<4;q=q.parentElement,n++){ t=(q.innerText||'').replace(/\s+/g,' ').trim(); if(t.length>3) break; }
  out.push({i:i,x:Math.round(r.left+scrollX),y:Math.round(r.top+scrollY),w:Math.round(r.width*100)/100,h:Math.round(r.height*100)/100,
   label:s.getAttribute('aria-label')||((s.querySelector('title')||{}).textContent)||'', ctx:t.slice(0,160), svg:c.outerHTML});
 });
 document.body.innerHTML='<pre id="o"></pre>'; document.getElementById('o').textContent='@@'+JSON.stringify(out)+'@@';
},400);});
</script>
"""
def harvest(path, w=1440, h=900, tmpdir=str(LIB_CACHE / "work")):
    path = Path(path).resolve()
    src = path.read_text(encoding="utf-8")
    inj = path.with_name("_h_" + path.name)
    inj.write_text(src.replace("</body>", JS + "</body>") if "</body>" in src else src + JS, encoding="utf-8")
    try:
        r = subprocess.run(["env", "-u", "DISPLAY", "-u", "WAYLAND_DISPLAY", "/usr/bin/chromium", "--headless=new", "--disable-gpu", "--no-sandbox",
                            f"--user-data-dir={tmpdir}/prof-" + path.stem, f"--window-size={w},{h}", "--virtual-time-budget=8000", "--dump-dom", "file://" + str(inj)],
                           capture_output=True, text=True, timeout=120)
    finally:
        inj.unlink(missing_ok=True)
    m = re.search(r'@@(.*)@@', r.stdout, re.S)
    if not m: return []
    return json.loads(html.unescape(m.group(1)))
if __name__ == "__main__":
    for it in harvest(sys.argv[1]):
        print(it["i"], it["x"], it["y"], it["w"], it["h"], "|", it["label"][:50], "|", it["ctx"][:60])
