// Minimal stand-in for the design tool's missing support.js, enough to draw its boards:
// <script type="text/x-dc"> defines `class Component extends DCLogic` with renderVals();
// the <x-dc> markup uses {{expr}}, <sc-for list as>, <sc-if value>. Not a full runtime.
(function () {
  class DCLogic {
    constructor(props) { this.props = props || {}; this.state = {}; }
    setState(s) { Object.assign(this.state, typeof s === 'function' ? s(this.state) : s); if (window.__dcRender) window.__dcRender(); }
    componentDidMount() {}
  }
  window.DCLogic = DCLogic;
  const ev = (expr, scope) => { try { return new Function('s', 'with(s){return (' + expr + ')}')(scope); } catch (e) { console.error('dc expr', expr, e.message); return undefined; } };
  const whole = /^\s*\{\{([\s\S]*)\}\}\s*$/;
  const interp = (str, scope) => str.replace(/\{\{([\s\S]*?)\}\}/g, (m, e) => { const v = ev(e, scope); return v == null ? '' : String(v); });
  function proc(node, scope, out) {
    for (const ch of Array.from(node.childNodes)) {
      if (ch.nodeType === 3) { out.appendChild(document.createTextNode(interp(ch.nodeValue, scope))); continue; }
      if (ch.nodeType !== 1) continue;
      const tag = ch.tagName.toLowerCase();
      if (tag === 'sc-for') {
        const list = ev(whole.exec(ch.getAttribute('list'))[1], scope) || [];
        list.forEach((item, i) => proc(ch, Object.assign({}, scope, { [ch.getAttribute('as')]: item, [(ch.getAttribute('as')) + 'Index']: i }), out));
        continue;
      }
      if (tag === 'sc-if') {
        if (ev(whole.exec(ch.getAttribute('value'))[1], scope)) proc(ch, scope, out);
        continue;
      }
      const el = ch.cloneNode(false);
      for (const a of Array.from(ch.attributes)) {
        const m = whole.exec(a.value);
        if (/^on/i.test(a.name) && m) { const f = ev(m[1], scope); el.removeAttribute(a.name); if (typeof f === 'function') el.addEventListener(a.name.slice(2).toLowerCase(), f); }
        else if (a.value.indexOf('{{') >= 0) el.setAttribute(a.name, interp(a.value, scope));
      }
      proc(ch, scope, el);
      out.appendChild(el);
    }
  }
  window.addEventListener('DOMContentLoaded', () => {
    const sc = document.querySelector('script[data-dc-script]'), root = document.querySelector('x-dc');
    if (!sc || !root) return;
    let props = {}; try { props = JSON.parse(sc.getAttribute('data-props') || '{}'); } catch (e) {}
    const Comp = new Function('DCLogic', sc.textContent + '\nreturn Component;')(DCLogic);
    const inst = new Comp(props);
    const tpl = root.cloneNode(true);
    window.__dcRender = () => {
      const vals = inst.renderVals ? inst.renderVals() : {};
      const out = root.cloneNode(false);
      proc(tpl, Object.assign({}, vals), out);
      root.replaceChildren(...Array.from(out.childNodes));
    };
    window.__dcRender();
    if (inst.componentDidMount) inst.componentDidMount();
  });
})();
