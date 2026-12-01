//! Scripts JS injectés pour extraire un snapshot numéroté (adapté aux petits modèles) et piloter le DOM.

pub(crate) const SNAPSHOT_JS: &str = r#"(() => {
  const title = document.title || '';
  const url = location.href || '';
  const text = (document.body && document.body.innerText ? document.body.innerText : '')
    .replace(/\n{3,}/g, '\n\n')
    .trim()
    .slice(0, 4500);
  const els = Array.from(document.querySelectorAll('a[href], button, input, select, textarea, [role="button"]'));
  const items = [];
  let idx = 1;
  for (const el of els) {
    const r = el.getBoundingClientRect();
    if (r.width <= 0 || r.height <= 0) continue;
    const style = getComputedStyle(el);
    if (style.visibility === 'hidden' || style.display === 'none') continue;
    el.setAttribute('data-earnest-ref', String(idx));
    const tag = el.tagName.toLowerCase();
    const role = el.getAttribute('type') || el.getAttribute('role') || '';
    const label = (el.innerText || el.getAttribute('aria-label') || el.getAttribute('placeholder') || el.getAttribute('value') || el.getAttribute('name') || '')
      .replace(/\s+/g, ' ').trim().slice(0, 60);
    items.push({ ref_id: idx, tag, role, label });
    idx += 1;
    if (idx > 60) break;
  }
  return { title, url, text, elements: items };
})()"#;

pub(crate) fn click_js(target: &str) -> String {
    let lit = serde_json::to_string(target).unwrap_or_else(|_| "\"\"".to_string());
    format!(
        r#"(() => {{
  const t = {lit};
  const sel = /^\d+$/.test(t) ? `[data-earnest-ref="${{t}}"]` : t;
  const el = document.querySelector(sel);
  if (!el) return {{ ok: false, error: "Élément introuvable: " + sel }};
  el.scrollIntoView({{ block: 'center', inline: 'center' }});
  el.click();
  return {{ ok: true, clicked: sel, tag: el.tagName.toLowerCase() }};
}})()"#
    )
}

pub(crate) fn type_js(target: &str, text: &str, submit: bool) -> String {
    let t_lit = serde_json::to_string(target).unwrap_or_else(|_| "\"\"".to_string());
    let v_lit = serde_json::to_string(text).unwrap_or_else(|_| "\"\"".to_string());
    format!(
        r#"(() => {{
  const t = {t_lit};
  const val = {v_lit};
  const sel = /^\d+$/.test(t) ? `[data-earnest-ref="${{t}}"]` : t;
  const el = document.querySelector(sel);
  if (!el) return {{ ok: false, error: "Champ introuvable: " + sel }};
  el.focus();
  const proto = el.tagName === 'TEXTAREA' ? HTMLTextAreaElement.prototype : HTMLInputElement.prototype;
  const setter = Object.getOwnPropertyDescriptor(proto, 'value')?.set;
  if (setter) setter.call(el, val); else el.value = val;
  el.dispatchEvent(new Event('input', {{ bubbles: true }}));
  el.dispatchEvent(new Event('change', {{ bubbles: true }}));
  if ({submit}) {{
    if (el.form) el.form.requestSubmit ? el.form.requestSubmit() : el.form.submit();
    else el.dispatchEvent(new KeyboardEvent('keydown', {{ key: 'Enter', code: 'Enter', keyCode: 13, bubbles: true }}));
  }}
  return {{ ok: true, typed_into: sel }};
}})()"#
    )
}
