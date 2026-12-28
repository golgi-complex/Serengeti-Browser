use crate::*;

pub(crate) fn transform_selection_script(mode: &str) -> String {
    r#"(() => {
  const mode = '__MODE__';
  const transform = (text) => {
    if (mode === 'upper') return text.toLocaleUpperCase();
    if (mode === 'lower') return text.toLocaleLowerCase();
    return text.toLocaleLowerCase().replace(/(^|[^\p{L}\p{N}_])(\p{L})/gu, (m, sep, ch) => sep + ch.toLocaleUpperCase());
  };
  const notify = (el) => { try { el.dispatchEvent(new Event('input', { bubbles: true })); } catch (e) {} };
  const active = document.activeElement;
  if (active && (active.tagName === 'INPUT' || active.tagName === 'TEXTAREA')) {
    const start = active.selectionStart;
    const end = active.selectionEnd;
    if (typeof start !== 'number' || typeof end !== 'number' || start === end) return;
    const value = active.value;
    const selected = value.slice(start, end);
    const changed = transform(selected);
    if (changed === selected) return;
    const next = value.slice(0, start) + changed + value.slice(end);
    const proto = active.tagName === 'TEXTAREA' ? HTMLTextAreaElement.prototype : HTMLInputElement.prototype;
    const setter = Object.getOwnPropertyDescriptor(proto, 'value')?.set;
    if (setter) setter.call(active, next); else active.value = next;
    try { active.setSelectionRange(start, start + changed.length); } catch (e) {}
    notify(active);
    return;
  }
  const selection = window.getSelection();
  if (!selection || selection.rangeCount === 0 || selection.isCollapsed) return;
  const range = selection.getRangeAt(0);
  const container = range.commonAncestorContainer;
  const element = container.nodeType === 1 ? container : container.parentElement;
  if (!(document.designMode === 'on' || (element && element.isContentEditable))) return;
  const selected = range.toString();
  const changed = transform(selected);
  if (changed === selected) return;
  range.deleteContents();
  const textNode = document.createTextNode(changed);
  range.insertNode(textNode);
  range.setStart(textNode, textNode.length);
  range.collapse(true);
  selection.removeAllRanges();
  selection.addRange(range);
  if (element && element.dispatchEvent) notify(element);
})();"#
        .replace("__MODE__", mode)
}


pub(crate) fn js_string_literal(value: &str) -> String {
    let mut out = String::from("\"");
    for ch in value.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{2028}' => out.push_str("\\u2028"),
            '\u{2029}' => out.push_str("\\u2029"),
            _ => out.push(ch),
        }
    }
    out.push('"');
    out
}


pub(crate) fn parse_text_replacements(raw: &str) -> Vec<(String, String)> {
    raw.lines()
        .filter_map(|line| {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                return None;
            }
            let pair = line
                .split_once("->")
                .or_else(|| line.split_once("=>"))
                .or_else(|| line.split_once('='));
            let (from, to) = pair?;
            let from = from.trim();
            if from.is_empty() {
                return None;
            }
            Some((from.to_string(), to.trim().to_string()))
        })
        .collect()
}


pub(crate) fn substitutions_config_js(settings: &Settings) -> String {
    let smart_quotes = setting_enabled(settings, SMART_QUOTES_KEY, true);
    let smart_dashes = setting_enabled(settings, SMART_DASHES_KEY, true);
    let replacements = parse_text_replacements(&settings.get(TEXT_REPLACEMENTS_KEY, ""));
    let mut items = String::new();
    for (index, (from, to)) in replacements.iter().enumerate() {
        if index > 0 {
            items.push(',');
        }
        items.push('[');
        items.push_str(&js_string_literal(from));
        items.push(',');
        items.push_str(&js_string_literal(to));
        items.push(']');
    }
    format!(
        "{{ smartQuotes: {}, smartDashes: {}, replacements: [{}] }}",
        smart_quotes, smart_dashes, items
    )
}


pub(crate) fn substitutions_script(settings: &Settings) -> String {
    let template = r#"(() => {
  const initialConfig = __CONFIG__;
  window.__serengetiSubstitutionsConfig = initialConfig;
  if (window.__serengetiSubstitutionsInstalled) {
    if (window.__serengetiSetSubstitutions) window.__serengetiSetSubstitutions(initialConfig);
    return;
  }
  window.__serengetiSubstitutionsInstalled = true;
  let config = initialConfig;
  let applying = false;
  window.__serengetiSetSubstitutions = (next) => {
    config = Object.assign({ smartQuotes: true, smartDashes: true, replacements: [] }, next || {});
  };

  const isRussianDocument = () => /^ru/i.test((document.documentElement && document.documentElement.lang) || navigator.language || '');
  const smartQuote = (prev, russian) => {
    const opening = !prev || /[\s([{<—–\-«„“"']/.test(prev);
    if (russian) return opening ? '«' : '»';
    return opening ? '“' : '”';
  };

  const replaceTrailing = (prefix, russian) => {
    let next = prefix;
    if (config.smartDashes) {
      if (next.endsWith('...')) {
        next = next.slice(0, -3) + '…';
      } else if (next.endsWith('--')) {
        next = next.slice(0, -2) + '—';
      }
    }
    if (config.smartQuotes && next.endsWith('"')) {
      const prev = next.length >= 2 ? next.charAt(next.length - 2) : '';
      if (prev !== '\\') next = next.slice(0, -1) + smartQuote(prev, russian);
    }
    const pairs = Array.isArray(config.replacements) ? config.replacements : [];
    for (let i = 0; i < pairs.length; i++) {
      const from = String(pairs[i][0] || '');
      const to = String(pairs[i][1] || '');
      if (from && next.endsWith(from)) {
        next = next.slice(0, -from.length) + to;
        break;
      }
    }
    return next;
  };

  const handleInput = (event) => {
    if (applying || event.isComposing) return;
    const inputType = event.inputType || '';
    if (/^delete|^history/.test(inputType)) return;
    const target = event.target;
    if (!target) return;
    const tag = target.tagName;
    const contentEditable = target.isContentEditable && tag !== 'INPUT' && tag !== 'TEXTAREA';
    if (tag !== 'INPUT' && tag !== 'TEXTAREA' && !contentEditable) return;
    const russian = isRussianDocument();

    if (tag === 'INPUT' || tag === 'TEXTAREA') {
      if (target.type === 'password' || target.disabled || target.readOnly) return;
      const caret = target.selectionStart;
      if (typeof caret !== 'number' || caret <= 0) return;
      const before = target.value.slice(0, caret);
      const changed = replaceTrailing(before, russian);
      if (changed === before) return;
      applying = true;
      try {
        const nextValue = changed + target.value.slice(caret);
        const proto = tag === 'TEXTAREA' ? HTMLTextAreaElement.prototype : HTMLInputElement.prototype;
        const setter = Object.getOwnPropertyDescriptor(proto, 'value')?.set;
        if (setter) setter.call(target, nextValue); else target.value = nextValue;
        const nextCaret = changed.length;
        try { target.setSelectionRange(nextCaret, nextCaret); } catch (e) {}
        target.dispatchEvent(new Event('input', { bubbles: true }));
      } finally {
        applying = false;
      }
      return;
    }

    const selection = window.getSelection();
    if (!selection || selection.rangeCount === 0 || selection.isCollapsed) return;
    const range = selection.getRangeAt(0);
    if (range.startContainer.nodeType !== 3) return;
    const node = range.startContainer;
    const offset = range.startOffset;
    if (offset <= 0) return;
    const before = node.nodeValue.slice(0, offset);
    const changed = replaceTrailing(before, russian);
    if (changed === before) return;
    applying = true;
    try {
      node.nodeValue = changed + node.nodeValue.slice(offset);
      const nextOffset = changed.length;
      range.setStart(node, nextOffset);
      range.collapse(true);
      selection.removeAllRanges();
      selection.addRange(range);
    } finally {
      applying = false;
    }
  };

  document.addEventListener('input', handleInput, true);
})();"#;
    template.replace("__CONFIG__", &substitutions_config_js(settings))
}


pub(crate) fn refresh_substitutions(app: &Application, settings: &Settings) {
    let config = substitutions_config_js(settings);
    let script = format!(
        "if (window.__serengetiSetSubstitutions) window.__serengetiSetSubstitutions({});",
        config
    );
    for window in app.windows() {
        let mut webviews = Vec::new();
        collect_webviews(window.upcast_ref::<gtk4::Widget>(), &mut webviews);
        for webview in webviews {
            webview.evaluate_javascript(
                script.as_str(),
                None,
                None,
                None::<&gio::Cancellable>,
                |_| {},
            );
        }
    }
}


pub(crate) fn show_text_replacements_dialog(
    window: &ApplicationWindow,
    settings: &Rc<Settings>,
    app: &Application,
) {
    let dialog = Window::builder()
        .title(tr("Текстовые замены", "Text Replacements"))
        .modal(true)
        .default_width(420)
        .default_height(360)
        .build();
    dialog.set_transient_for(Some(window));

    let content = GtkBox::new(Orientation::Vertical, 10);
    content.set_margin_top(18);
    content.set_margin_bottom(18);
    content.set_margin_start(18);
    content.set_margin_end(18);

    let heading = Label::new(Some(tr("Текстовые замены", "Text Replacements")));
    heading.add_css_class("title-4");
    heading.set_xalign(0.0);
    content.append(&heading);

    let hint = Label::new(Some(tr(
        "Каждая строка: что -> на что. Например: привет -> здравствуйте",
        "One rule per line: what -> with. For example: teh -> the",
    )));
    hint.add_css_class("dim-label");
    hint.set_xalign(0.0);
    hint.set_wrap(true);
    hint.set_max_width_chars(50);
    content.append(&hint);

    let scroller = ScrolledWindow::new();
    scroller.set_vexpand(true);
    scroller.set_min_content_height(190);
    let view = gtk4::TextView::new();
    view.set_wrap_mode(gtk4::WrapMode::WordChar);
    view.set_left_margin(8);
    view.set_right_margin(8);
    view.set_top_margin(8);
    view.set_bottom_margin(8);
    view.buffer().set_text(&settings.get(TEXT_REPLACEMENTS_KEY, ""));
    scroller.set_child(Some(&view));
    content.append(&scroller);

    let buttons = GtkBox::new(Orientation::Horizontal, 8);
    buttons.set_halign(Align::End);
    let cancel_button = Button::with_label(tr("Отмена", "Cancel"));
    let save_button = Button::with_label(tr("Сохранить", "Save"));
    save_button.add_css_class("suggested-action");
    buttons.append(&cancel_button);
    buttons.append(&save_button);
    content.append(&buttons);
    dialog.set_child(Some(&content));

    {
        let d = dialog.clone();
        cancel_button.connect_clicked(move |_| d.close());
    }
    {
        let d = dialog.clone();
        let settings = settings.clone();
        let app = app.clone();
        let view = view.clone();
        save_button.connect_clicked(move |_| {
            let buffer = view.buffer();
            let (start, end) = buffer.bounds();
            let raw = buffer.text(&start, &end, true).to_string();
            settings.set(TEXT_REPLACEMENTS_KEY, &raw);
            refresh_substitutions(&app, &settings);
            d.close();
        });
    }

    dialog.present();
}


pub(crate) fn autofill_script(name: &str, email: &str, phone: &str, address: &str) -> String {
    let template = r#"(() => {
  const profile = { name: __NAME__, email: __EMAIL__, phone: __PHONE__, address: __ADDRESS__ };
  const fields = Array.from(document.querySelectorAll('input, textarea'));
  const isVisible = (el) => !el.disabled && !el.readOnly && el.type !== 'hidden' && el.getClientRects().length > 0;
  const descriptor = (el) => [
    el.name || '', el.id || '', el.placeholder || '', el.getAttribute('aria-label') || '',
    el.getAttribute('autocomplete') || '', el.type || ''
  ].join(' ').toLowerCase();
  const pick = (el) => {
    if (!isVisible(el)) return '';
    const type = (el.type || '').toLowerCase();
    if (['password', 'checkbox', 'radio', 'hidden', 'file', 'submit', 'button', 'reset'].includes(type)) return '';
    const text = descriptor(el);
    const autocomplete = (el.getAttribute('autocomplete') || '').toLowerCase();
    if (profile.email && (type === 'email' || autocomplete.includes('email') || /e-?mail|mail|почт/.test(text))) return profile.email;
    if (profile.phone && (type === 'tel' || autocomplete.includes('tel') || /phone|mobile|tel|телефон|тел\./.test(text))) return profile.phone;
    if (profile.address && (autocomplete.includes('address') || /address|street|адрес|улиц/.test(text))) return profile.address;
    if (profile.name && (autocomplete === 'name' || /(^|[^a-zа-я])(name|fullname|fio|имя|фио|фамилия)([^a-zа-я]|$)/.test(text))) return profile.name;
    return '';
  };
  const setValue = (el, value) => {
    const proto = el.tagName === 'TEXTAREA' ? HTMLTextAreaElement.prototype : HTMLInputElement.prototype;
    const setter = Object.getOwnPropertyDescriptor(proto, 'value')?.set;
    if (setter) setter.call(el, value); else el.value = value;
    el.dispatchEvent(new Event('input', { bubbles: true }));
    el.dispatchEvent(new Event('change', { bubbles: true }));
  };
  let filled = 0;
  for (const el of fields) {
    const value = pick(el);
    if (!value || !String(value).trim()) continue;
    setValue(el, value);
    filled++;
  }
  return filled;
})();"#;
    template
        .replace("__NAME__", &js_string_literal(name))
        .replace("__EMAIL__", &js_string_literal(email))
        .replace("__PHONE__", &js_string_literal(phone))
        .replace("__ADDRESS__", &js_string_literal(address))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_text_replacements() {
        let raw = "# comment\n\nfoo -> bar\n  a=>b \n x = y \n-> ignored\nempty =\n";
        assert_eq!(
            parse_text_replacements(raw),
            vec![
                ("foo".to_string(), "bar".to_string()),
                ("a".to_string(), "b".to_string()),
                ("x".to_string(), "y".to_string()),
                ("empty".to_string(), String::new()),
            ]
        );
    }

    #[test]
    fn escapes_js_string_literal() {
        assert_eq!(
            js_string_literal("a\"b\\c\n\t\u{2028}"),
            "\"a\\\"b\\\\c\\n\\t\\u2028\""
        );
    }
}
