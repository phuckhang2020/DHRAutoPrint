// Tiêm vào trang (Windchill) để tìm và thao tác phần tử theo DOM, không theo tọa độ màn hình.
// Tìm trong document, mọi iframe cùng origin và shadow root mở. Mọi hàm đồng bộ, trả dữ liệu JSON.
(function () {
  if (window.__dhr && window.__dhr.version === 2) return;
  const documents = (root) => {
    const result = [root];
    for (const frame of root.querySelectorAll("iframe, frame")) {
      try { if (frame.contentDocument) result.push(...documents(frame.contentDocument)); } catch (e) { /* khác origin */ }
    }
    return result;
  };
  const cssAll = (root, selector) => {
    const found = [...root.querySelectorAll(selector)];
    for (const host of root.querySelectorAll("*")) if (host.shadowRoot) found.push(...cssAll(host.shadowRoot, selector));
    return found;
  };
  const xpathAll = (doc, xpath) => {
    const snapshot = doc.evaluate(xpath, doc, null, XPathResult.ORDERED_NODE_SNAPSHOT_TYPE, null);
    const found = [];
    for (let i = 0; i < snapshot.snapshotLength; i++) if (snapshot.snapshotItem(i).nodeType === 1) found.push(snapshot.snapshotItem(i));
    return found;
  };
  const visible = (el) => {
    if (!el.isConnected || !el.getClientRects().length) return false;
    const style = el.ownerDocument.defaultView.getComputedStyle(el);
    return style.visibility !== "hidden" && style.display !== "none";
  };
  const all = (locator) => {
    const found = [];
    for (const doc of documents(document)) {
      try { found.push(...(locator.kind === "xpath" ? xpathAll(doc, locator.value) : cssAll(doc, locator.value))); } catch (e) { throw new Error("selector: " + e.message); }
    }
    return found;
  };
  const find = (locator) => all(locator).find(visible) || null;
  const usable = (el) => el && !el.disabled && el.getAttribute("aria-disabled") !== "true";
  const fire = (el, type, Ctor, extra) => {
    const view = el.ownerDocument.defaultView;
    const rect = el.getBoundingClientRect();
    const init = Object.assign({ bubbles: true, cancelable: true, composed: true, view, button: 0, buttons: type.endsWith("down") ? 1 : 0, detail: 1,
      clientX: rect.left + rect.width / 2, clientY: rect.top + rect.height / 2 }, extra || {});
    const C = view[Ctor] || view.MouseEvent;
    el.dispatchEvent(new C(type, init));
  };
  const setNative = (el, value) => {
    const proto = el instanceof el.ownerDocument.defaultView.HTMLTextAreaElement ? "HTMLTextAreaElement" : "HTMLInputElement";
    const setter = Object.getOwnPropertyDescriptor(el.ownerDocument.defaultView[proto].prototype, "value")?.set;
    if (setter) setter.call(el, value); else el.value = value;
    el.dispatchEvent(new (el.ownerDocument.defaultView.Event)("input", { bubbles: true }));
  };
  const isField = (el) => "value" in el && /^(INPUT|TEXTAREA)$/.test(el.tagName);
  window.__dhr = {
    version: 2,
    state: () => ({ href: location.href, ready: document.readyState }),
    contentType: () => document.contentType || "",
    // Trang đang hiển thị thẳng một file (MP3, PDF…): tải lại chính file đó bằng blob
    // cùng tên miền để trình duyệt phát sự kiện tải (thuộc tính download được chấp nhận).
    saveSelf: () => {
      let name = "download";
      try { name = decodeURIComponent(location.pathname.split("/").pop()) || name; } catch (e) { /* giữ tên mặc định */ }
      fetch(location.href, { credentials: "include" }).then(async (response) => {
        const header = response.headers.get("content-disposition") || "";
        const match = /filename\*=(?:UTF-8'')?([^;]+)|filename="?([^";]+)"?/i.exec(header);
        if (match) { try { name = decodeURIComponent((match[1] || match[2]).trim()); } catch (e) { name = (match[1] || match[2]).trim(); } }
        const link = document.createElement("a");
        link.href = URL.createObjectURL(await response.blob());
        link.download = name;
        (document.body || document.documentElement).append(link);
        link.click();
      });
      return { ok: true };
    },
    // Số phần tử khớp và số phần tử đang hiển thị/dùng được.
    probe: (locator) => {
      const list = all(locator);
      const shown = list.filter(visible);
      return { count: list.length, visible: shown.length, usable: shown.some(usable) };
    },
    click: (locator) => {
      const el = find(locator);
      if (!usable(el)) return { ok: false };
      el.scrollIntoView({ block: "center", inline: "center" });
      fire(el, "pointerdown", "PointerEvent"); fire(el, "mousedown", "MouseEvent");
      if (el.focus) el.focus();
      fire(el, "pointerup", "PointerEvent"); fire(el, "mouseup", "MouseEvent");
      el.click();
      return { ok: true };
    },
    // Chuẩn bị nhập: cuộn tới, focus; clear = xóa giá trị cũ.
    focus: (locator, clear) => {
      const el = find(locator);
      if (!usable(el)) return { ok: false };
      el.scrollIntoView({ block: "center", inline: "center" });
      fire(el, "mousedown", "MouseEvent"); el.focus(); fire(el, "mouseup", "MouseEvent");
      if (!clear) return { ok: true, field: isField(el) };
      if (isField(el)) { setNative(el, ""); el.select?.(); }
      else if (el.isContentEditable) { const range = el.ownerDocument.createRange(); range.selectNodeContents(el); const sel = el.ownerDocument.defaultView.getSelection(); sel.removeAllRanges(); sel.addRange(range); }
      return { ok: true, field: isField(el) };
    },
    // Sau khi nhập bằng CDP: kiểm tra giá trị, nếu chưa đúng thì gán trực tiếp; phát change.
    commit: (locator, text) => {
      const el = find(locator);
      if (!el) return { ok: false };
      if (isField(el) && el.value !== text) setNative(el, text);
      el.dispatchEvent(new (el.ownerDocument.defaultView.Event)("change", { bubbles: true }));
      return { ok: true, value: isField(el) ? el.value : el.textContent };
    },
    highlight: (locator) => {
      const list = all(locator).filter(visible);
      list.forEach((el, i) => {
        const old = el.style.outline;
        el.style.outline = i === 0 ? "3px solid #e11d48" : "2px dashed #f59e0b";
        if (i === 0) el.scrollIntoView({ block: "center", inline: "center" });
        setTimeout(() => { el.style.outline = old; }, 4000);
      });
      return { visible: list.length };
    },
  };
})();
