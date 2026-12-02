// Anarc in-page indexer: runs in isolated world, walks DOM, extracts interactive refs.
(function() {
  function isVisible(el) {
    if (!el || el.nodeType !== 1) return false;
    const rect = el.getBoundingClientRect();
    if (rect.width <= 0 || rect.height <= 0) return false;
    const style = window.getComputedStyle(el);
    if (style.display === 'none' || style.visibility === 'hidden' || style.opacity === '0') return false;
    if (el.closest && el.closest('[aria-hidden="true"]')) return false;
    return true;
  }

  function isInViewport(rect) {
    const vh = window.innerHeight || document.documentElement.clientHeight;
    const vw = window.innerWidth || document.documentElement.clientWidth;
    return rect.top < vh && rect.bottom > 0 && rect.left < vw && rect.right > 0;
  }

  function getAccessibleName(el, maxLen) {
    maxLen = maxLen || 40;
    let name = el.getAttribute('aria-label');
    if (name) return name.trim().slice(0, maxLen);

    const labelledBy = el.getAttribute('aria-labelledby');
    if (labelledBy) {
      const labelEl = document.getElementById(labelledBy);
      if (labelEl && labelEl.innerText) return labelEl.innerText.trim().slice(0, maxLen);
    }

    if (el.id) {
      const label = document.querySelector(`label[for="${el.id}"]`);
      if (label && label.innerText) return label.innerText.trim().slice(0, maxLen);
    }
    const parentLabel = el.closest ? el.closest('label') : null;
    if (parentLabel && parentLabel.innerText) {
      return parentLabel.innerText.trim().slice(0, maxLen);
    }

    if (el.tagName === 'INPUT' || el.tagName === 'TEXTAREA' || el.isContentEditable) {
      if (el.getAttribute('aria-label')) return el.getAttribute('aria-label').trim().slice(0, maxLen);
      if (el.placeholder) return el.placeholder.trim().slice(0, maxLen);
      if (el.getAttribute('data-placeholder')) return el.getAttribute('data-placeholder').trim().slice(0, maxLen);
      if (el.value && el.type !== 'password') return el.value.trim().slice(0, maxLen);
    }

    if (el.innerText && el.innerText.trim()) {
      return el.innerText.trim().replace(/\s+/g, ' ').slice(0, maxLen);
    }

    if (el.title) return el.title.trim().slice(0, maxLen);
    if (el.getAttribute('alt')) return el.getAttribute('alt').trim().slice(0, maxLen);
    if (el.getAttribute('src')) return el.getAttribute('src').split('/').pop().slice(0, maxLen);

    return '';
  }

  function getKind(el) {
    const tag = el.tagName.toLowerCase();
    const role = (el.getAttribute('role') || '').toLowerCase();

    if (tag === 'input') {
      const type = (el.getAttribute('type') || 'text').toLowerCase();
      if (type === 'checkbox' || type === 'radio') return 'c';
      if (type === 'file') return 'f';
      if (type === 'submit' || type === 'button' || type === 'reset') return 'b';
      return 'i';
    }
    if (tag === 'textarea' || el.isContentEditable || el.hasAttribute('contenteditable') || role === 'textbox') return 'i';
    if (tag === 'button') return 'b';
    if (tag === 'a' && el.hasAttribute('href')) return 'l';
    if (tag === 'select') return 's';
    if (tag === 'option') return 'o';
    if (tag === 'canvas' || tag === 'svg' || tag === 'video' || tag === 'img' || tag === 'iframe') return 'm';

    if (role === 'button') return 'b';
    if (role === 'link') return 'l';
    if (role === 'checkbox' || role === 'radio' || role === 'switch') return 'c';
    if (role === 'combobox' || role === 'listbox') return 's';
    if (role === 'option' || role === 'menuitem' || role === 'tab') return 'o';

    const style = window.getComputedStyle(el);
    if (style.cursor === 'pointer' || el.hasAttribute('onclick') || el.tabIndex >= 0) {
      return 'x';
    }
    return null;
  }

  function getFlags(el, kind) {
    const flags = [];
    const tag = el.tagName.toLowerCase();
    const type = (el.getAttribute('type') || '').toLowerCase();

    if (tag === 'canvas') flags.push('canvas');
    if (tag === 'iframe') flags.push('iframe');

    if (type === 'password') flags.push('secret');
    // SPAs such as LinkedIn leave aria-disabled="true" on an actionable button.
    // Trust the native property when present; for ARIA-only widgets, require a
    // visibly inert state before reporting disabled.
    const nativeDisabled = 'disabled' in el ? el.disabled === true : false;
    let ariaDisabled = el.getAttribute('aria-disabled') === 'true' && !('disabled' in el);
    if (ariaDisabled) {
      const s = window.getComputedStyle(el);
      const inert = s.pointerEvents === 'none' || s.cursor === 'not-allowed' ||
        (s.opacity !== '' && parseFloat(s.opacity) <= 0.6);
      if (!inert) ariaDisabled = false;
    }
    if (nativeDisabled || ariaDisabled) flags.push('disabled');
    if (el.required || el.getAttribute('aria-required') === 'true') flags.push('req');

    const isInvalid = el.getAttribute('aria-invalid') === 'true' ||
      (el.classList && (el.classList.contains('error') || el.classList.contains('is-invalid')));
    if (isInvalid) flags.push('err');

    if (kind === 'c') {
      flags.push(el.checked ? 'on' : 'off');
    }

    if (document.activeElement === el) flags.push('focus');

    if (kind === 'b') {
      const cls = (el.className || '').toString().toLowerCase();
      if (cls.includes('primary') || type === 'submit') flags.push('primary');
    }

    return flags;
  }

  function getPath(el) {
    const parts = [];
    let cur = el;
    while (cur && cur.nodeType === 1 && cur !== document.body && parts.length < 5) {
      let part = cur.tagName.toLowerCase();
      if (cur.id) {
        part += '#' + cur.id;
        parts.unshift(part);
        break;
      } else if (cur.classList && cur.classList.length > 0) {
        part += '.' + Array.from(cur.classList).slice(0, 2).join('.');
      }
      parts.unshift(part);
      cur = cur.parentElement;
    }
    return parts.join('>');
  }

  function collectElementsWithShadow(root, out) {
    if (!root) return;
    const candidates = root.querySelectorAll('input, button, select, textarea, [contenteditable], [role="textbox"], rich-textarea, a[href], [role], [tabindex], [onclick], canvas, svg, video, img, iframe');
    for (let i = 0; i < candidates.length; i++) {
      out.push(candidates[i]);
      if (candidates[i].shadowRoot) {
        collectElementsWithShadow(candidates[i].shadowRoot, out);
      }
    }
  }

  window.__anarc_index = function(scope, maxNameLen) {
    scope = scope || 'view';
    maxNameLen = maxNameLen || (scope === 'main' ? 120 : 40);
    const all = [];
    const elements = [];
    collectElementsWithShadow(document, elements);

    for (let i = 0; i < elements.length; i++) {
      const el = elements[i];
      if (!isVisible(el)) continue;

      const rect = el.getBoundingClientRect();
      if (scope === 'view' && !isInViewport(rect)) continue;

      const kind = getKind(el);
      if (!kind) continue;

      const name = getAccessibleName(el, maxNameLen);
      const flags = getFlags(el, kind);
      const path = getPath(el);
      const isBanner = Boolean(el.closest && el.closest('[role="banner"], [role="alert"], .cookie-banner, #cookie-banner, .banner, .toast, .alert'));
      const isDialog = Boolean(el.closest && el.closest('dialog, [role="dialog"], [role="alertdialog"], [role="menu"], [role="listbox"], [aria-modal="true"], [data-radix-popper-content-wrapper], .modal, .popover'));

      all.push({
        kind,
        name,
        flags,
        x: Math.round(rect.left + rect.width / 2),
        y: Math.round(rect.top + rect.height / 2),
        box: [Math.round(rect.left), Math.round(rect.top), Math.round(rect.width), Math.round(rect.height)],
        path,
        is_banner: isBanner,
        is_dialog: isDialog
      });
    }

    const scrollY = window.scrollY || document.documentElement.scrollTop || 0;
    const scrollMax = Math.max(0, (document.documentElement.scrollHeight || document.body.scrollHeight) - window.innerHeight);
    const scrollRemaining = Math.max(0, Math.round(scrollMax - scrollY));

    return JSON.stringify({
      title: document.title || '',
      url: location.href || '',
      scroll_remaining: scrollRemaining,
      elements: all
    });
  };

  function lastVisibleText(selector) {
    const candidates = document.querySelectorAll(selector);
    for (let i = candidates.length - 1; i >= 0; i--) {
      const el = candidates.item(i);
      if (isVisible(el) && el.innerText?.trim()) return el.innerText.trim();
    }
    return '';
  }

  // Chat/message bubbles are usually plain divs, not <article>. Detect a
  // messaging surface by walking up from a visible composer and collecting
  // message-shaped descendants near it. Feed cards elsewhere on the page are
  // deliberately ignored.
  const CHAT_SELECTORS = [
    '[role="log"]',
    '[data-message]',
    '[data-message-author-role]',
    '[data-testid*="message" i]',
    '[class*="msg-s-" i]',
    '[class*="message-bubble" i]',
    '[class*="chat-message" i]',
    '[class*="bubble" i]',
    '[aria-live="polite"]',
    '[role="listitem"][class*="message" i]'
  ];
  const STRONG_CHAT_SELECTORS = new Set([
    '[role="log"]',
    '[data-message]',
    '[data-message-author-role]',
    '[data-testid*="message" i]',
    '[class*="msg-s-" i]',
    '[class*="message-bubble" i]',
    '[class*="chat-message" i]'
  ]);

  function visibleComposer() {
    const nodes = document.querySelectorAll('[contenteditable="true"], textarea, [role="textbox"]');
    for (let i = 0; i < nodes.length; i++) {
      if (isVisible(nodes[i])) return nodes[i];
    }
    return null;
  }

  function chatMessages(composer) {
    if (!composer) return [];
    let scope = composer.parentElement;
    for (let depth = 0; depth < 7 && scope; depth++, scope = scope.parentElement) {
      for (const selector of CHAT_SELECTORS) {
        const nodes = Array.from(scope.querySelectorAll(selector)).filter(n =>
          isVisible(n) && n !== composer && !n.contains(composer) && n.innerText && n.innerText.trim()
        );
        if (nodes.length === 0) continue;
        // Keep leaf-most matches so a wrapper and its children do not duplicate text.
        const leaves = nodes.filter(n => !nodes.some(other => other !== n && other.contains(n)));
        const text = leaves
          .map(n => n.innerText.trim().replace(/\s+/g, ' '))
          .filter(Boolean)
          .slice(-200);
        if (text.length >= 2 || (text.length === 1 && STRONG_CHAT_SELECTORS.has(selector))) {
          return text;
        }
      }
    }
    return [];
  }

  function lastMessage() {
    const chat = chatMessages(visibleComposer());
    if (chat.length) return chat.join('\n');
    return lastVisibleText('article, [role=article], [data-message], [data-message-author-role]')
      || lastVisibleText('main > div:last-child, [role=main] > div:last-child');
  }

  window.__anarc_wait_stable = async function(ms) {
    const start = performance.now();
    let lastChange = start;
    const length = () => (lastMessage() || (document.querySelector('main,[role=main]') || document.body)?.innerText || '').length;
    let previous = length();
    while (true) {
      const now = performance.now();
      const current = length();
      if (current !== previous) {
        previous = current;
        lastChange = now;
      }
      if (now - start >= 30000) return 'streaming';
      if (now - lastChange >= ms) return window.__anarc_index('view');
      await new Promise(resolve => setTimeout(resolve, Math.min(100, ms, 30000 - (now - start))));
    }
  };

  window.__anarc_wait_stream = async function(quiescentMs, maxTimeoutMs) {
    quiescentMs = quiescentMs || 1000;
    maxTimeoutMs = maxTimeoutMs || 30000;
    const start = performance.now();
    let lastChange = start;
    let sawStreaming = false;

    const isStreamingIndicatorPresent = () => {
      const stopBtn = document.querySelector(
        'button[aria-label*="Stop" i], button[data-testid*="stop-button" i], button[data-testid*="stop" i], [aria-label*="Stop generating" i], [aria-label*="Stop response" i], .result-streaming, [data-is-streaming="true"]'
      );
      return Boolean(stopBtn && isVisible(stopBtn));
    };

    const length = () => (lastMessage() || (document.querySelector('main,[role=main]') || document.body)?.innerText || '').length;
    let previous = length();

    while (true) {
      const now = performance.now();
      const current = length();
      const streaming = isStreamingIndicatorPresent();

      if (streaming) {
        sawStreaming = true;
      }

      if (current !== previous) {
        previous = current;
        lastChange = now;
      }

      // If streaming was previously detected and now stop button is gone + quiescent
      if (sawStreaming && !streaming && (now - lastChange >= Math.min(quiescentMs, 500))) {
        return window.__anarc_index('view');
      }

      // If text hasn't changed for quiescentMs and no streaming indicator is active
      if (!streaming && (now - lastChange >= quiescentMs) && current > 0) {
        return window.__anarc_index('view');
      }

      if (now - start >= maxTimeoutMs) {
        return streaming ? 'streaming' : window.__anarc_index('view');
      }

      await new Promise(resolve => setTimeout(resolve, Math.min(100, quiescentMs, maxTimeoutMs - (now - start))));
    }
  };

  window.__anarc_wait_for = async function(condition, target, timeoutMs) {
    timeoutMs = timeoutMs || 30000;
    const start = performance.now();
    condition = (condition || '').toLowerCase().trim();
    target = target || '';

    function checkCondition() {
      const bodyText = (document.querySelector('main,[role=main]') || document.body)?.innerText || '';
      switch (condition) {
        case 'text_appears':
          return target ? bodyText.includes(target) : true;
        case 'text_disappears':
          return target ? !bodyText.includes(target) : true;
        case 'selector_appears':
          if (!target) return false;
          try {
            const el = document.querySelector(target);
            return Boolean(el && isVisible(el));
          } catch (_) { return false; }
        case 'selector_disappears':
          if (!target) return true;
          try {
            const el = document.querySelector(target);
            return !el || !isVisible(el);
          } catch (_) { return true; }
        default:
          return target ? bodyText.includes(target) : true;
      }
    }

    if (condition === 'stable') {
      await window.__anarc_wait_stable(Math.min(timeoutMs, 2000));
      const elapsed = Math.round(performance.now() - start);
      return JSON.stringify({
        ok: true,
        condition: 'stable',
        elapsed_ms: elapsed,
        url: location.href || '',
        title: document.title || ''
      });
    }

    while (true) {
      if (checkCondition()) {
        const elapsed = Math.round(performance.now() - start);
        return JSON.stringify({ ok: true, condition: condition, elapsed_ms: elapsed });
      }
      const now = performance.now();
      if (now - start >= timeoutMs) {
        return JSON.stringify({
          ok: false,
          error: 'wait_for timed out after ' + Math.round(timeoutMs) + 'ms waiting for ' + condition + (target ? ' ("' + target + '")' : '')
        });
      }
      await new Promise(resolve => setTimeout(resolve, Math.min(200, timeoutMs - (now - start))));
    }
  };

  // Read a single indexed element (by its DOM path) including descendants.
  // `x`/`y` are the ref's recorded center, used to disambiguate identical paths.
  window.__anarc_read_ref = function(path, maxChars, x, y) {
    if (!path) return '';
    let nodes = [];
    try {
      nodes = Array.from(document.querySelectorAll(path));
    } catch (e) {
      return '';
    }
    let best = null;
    let bestDistance = Infinity;
    for (const node of nodes) {
      if (!isVisible(node)) continue;
      const rect = node.getBoundingClientRect();
      const dx = (rect.left + rect.width / 2) - (x || 0);
      const dy = (rect.top + rect.height / 2) - (y || 0);
      const distance = dx * dx + dy * dy;
      if (distance < bestDistance) {
        bestDistance = distance;
        best = node;
      }
    }
    if (!best) return '';
    const clone = best.cloneNode(true);
    const remove = clone.querySelectorAll('script, style, noscript, svg');
    remove.forEach(n => n.remove());
    let text = (clone.innerText || clone.textContent || '').trim();
    text = text.replace(/[ \t]+/g, ' ').replace(/\n\s*\n+/g, '\n\n').trim();
    if (!text) return '';
    if (text.length > maxChars) {
      text = text.slice(0, maxChars) + `\n… (trimmed to ${maxChars} chars)`;
    }
    return text;
  };

  window.__anarc_read = function(mode, maxChars) {
    mode = mode || 'text';
    maxChars = maxChars || 4000;

    const last = mode === 'last' ? lastMessage() : '';
    if (last) return last.slice(0, maxChars);
    if (mode === 'outline') {
      const headings = Array.from(document.querySelectorAll('h1, h2, h3, h4, h5, h6'))
        .filter(isVisible)
        .map(h => {
          const level = parseInt(h.tagName.substring(1), 10);
          const indent = '  '.repeat(Math.max(0, level - 1));
          return `${indent}h${level}: ${h.innerText.trim().replace(/\s+/g, ' ')}`;
        });
      const out = headings.join('\n');
      return out.length > maxChars ? out.slice(0, maxChars) + `\n… (trimmed to ${maxChars} chars)` : out;
    }

    if (mode === 'links') {
      const links = Array.from(document.querySelectorAll('a[href]'))
        .filter(isVisible)
        .map(a => `${(a.innerText || '').replace(/\s+/g, ' ').trim() || 'unnamed'} -> ${a.getAttribute('href')}`)
        .filter(l => l.length > 4);
      const out = [];
      let len = 0;
      for (const l of links) {
        if (len + l.length + 1 > maxChars) break;
        out.push(l);
        len += l.length + 1;
        if (out.length >= 100) break;
      }
      return out.join('\n');
    }

    if (mode === 'table') {
      const tables = Array.from(document.querySelectorAll('table')).filter(isVisible);
      const lines = [];
      let len = 0;
      for (const t of tables) {
        const rows = Array.from(t.querySelectorAll('tr'));
        for (const r of rows) {
          const cells = Array.from(r.querySelectorAll('th, td')).map(c => c.innerText.trim().replace(/[\t\r\n]+/g, ' '));
          const line = cells.join('\t');
          if (len + line.length + 1 > maxChars) {
            return lines.join('\n') + `\n… (trimmed to ${maxChars} chars)`;
          }
          lines.push(line);
          len += line.length + 1;
        }
        lines.push('---');
        len += 4;
      }
      return lines.join('\n');
    }

    if (mode === 'cards' || mode === 'list') {
      const candidates = Array.from(document.querySelectorAll('li, [role="listitem"], [role="row"], article, [data-testid*="card"], [class*="card"], [class*="result"]'))
        .filter(isVisible);
      const seenCards = new Set();
      const cards = [];
      let totalLen = 0;
      for (const el of candidates) {
        if (el.closest('nav, header, footer')) continue;
        // Skip outer containers that wrap multiple other candidate cards
        if (el.querySelector && el.querySelectorAll('li, [role="listitem"], article').length > 2) continue;
        const rawText = (el.innerText || '').trim();
        if (!rawText || rawText.length < 4) continue;
        const parts = [];
        const seenParts = new Set();
        for (const line of rawText.split(/\n+/)) {
          const clean = line.replace(/[ \t]+/g, ' ').trim();
          if (!clean) continue;
          const key = clean.toLowerCase();
          if (!seenParts.has(key)) {
            seenParts.add(key);
            parts.push(clean);
          }
        }
        const summary = parts.join(' · ');
        if (!summary || seenCards.has(summary)) continue;
        seenCards.add(summary);
        if (totalLen + summary.length + 1 > maxChars) break;
        cards.push(summary);
        totalLen += summary.length + 1;
        if (cards.length >= 80) break;
      }
      return cards.join('\n');
    }

    // Default 'text' mode: chat bubbles first when a messaging surface is
    // detected, otherwise the existing readability-style extraction.
    const chat = chatMessages(visibleComposer());
    let text = '';
    if (chat.length) {
      text = chat.join('\n');
    } else {
      const articles = document.querySelectorAll('article, [data-message-author-role="assistant"], [data-message-author-role="user"]');
      if (articles.length > 0) {
        const parts = [];
        articles.forEach(art => {
          const clone = art.cloneNode(true);
          const remove = clone.querySelectorAll('script, style, noscript, svg, nav, footer, header, button');
          remove.forEach(n => n.remove());
          const t = (clone.innerText || clone.textContent || '').trim();
          if (t) parts.push(t);
        });
        text = parts.join('\n\n---\n\n');
      } else {
        const main = document.querySelector('main, [role="main"]') || document.body;
        const clone = main.cloneNode(true);
        const remove = clone.querySelectorAll('script, style, noscript, svg, nav, footer, header, button');
        remove.forEach(n => n.remove());
        text = clone.innerText || clone.textContent || '';
      }
    }
    text = text.replace(/[ \t]+/g, ' ').replace(/\n\s*\n+/g, '\n\n').trim();
    if (mode === 'last') {
      // Approximate the final 800 tokens using the same 3.5 bytes/token as telemetry.
      const bytes = new TextEncoder().encode(text);
      return new TextDecoder().decode(bytes.slice(-Math.min(maxChars, 2800))).replace(/^�/, '');
    }
    if (text.length > maxChars) {
      text = text.slice(0, maxChars) + `\n… (trimmed to ${maxChars} chars)`;
    }
    return text;
  };
})();
