import { t, setLanguage, language } from "./i18n.js";

const invoke = window.__TAURI__?.core.invoke;
const $ = (selector) => document.querySelector(selector);
const escapeHtml = (value) => String(value ?? "").replace(/[&<>"']/g, (c) => ({
  "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;",
})[c]);
const e = escapeHtml;
const state = {
  page: "overview", tab: "sku", revision: 0, settings: { skus: [], families: [], custom_values: [] }, persistedSettings: { skus: [], families: [], custom_values: [] },
  batches: [], paste: "", preview: null, printResult: null,
  // Phạm vi in theo batch: { [số batch]: { all, docs: { [mã]: bool }, blank, set } }.
  scope: {}, presetFilter: "", history: { text: "", runs: null, loading: false, error: "" }, datePreview: {},
  sku: 0, doc: 0, version: 0, family: 0, custom: 0, dirty: false, working: false,
  ready: false, loading: true, loadError: "",
  templateSheets: {}, printers: null, printersError: "", target: "printer:", skipRevisionHistory: true, pdfMerge: false, pdfPrinter: "printer:", pdfExported: false,
  versionStatus: null, automationRunning: false, progress: null, compiled: {},
  versionTables: { sku: null, document: null }, vfilter: { sku: { text: "" }, document: { text: "", status: "" } }, autoMark: "", autoUpdating: false, versionTab: "sku",
  log: { preset: "24h", from: "", to: "", user: "", page: null, loading: false, error: "" },
  backup: { created: null, info: null, dest: "", result: null },
  skuFilter: "", customFilter: { text: "", kind: "" }, solSection: "general", windchillSection: "connect",
  update: { status: "checking", current: "", info: null, error: "" },
  solFilter: {}, trial: { sku: "", lot: "", quantity: "", results: null },
};
try { state.target = localStorage.getItem("dhr-target") || "printer:"; } catch (error) { console.error("Không đọc được đích in:", error); }
try { state.pdfMerge = localStorage.getItem("dhr-pdf-merge") === "true"; } catch (error) { console.error("Không đọc được tuỳ chọn gộp PDF:", error); }
try { state.pdfPrinter = localStorage.getItem("dhr-pdf-printer") || "printer:"; } catch (error) { state.pdfPrinter = "printer:"; console.error("Không đọc được máy in sau PDF:", error); }
try { state.skipRevisionHistory = localStorage.getItem("dhr-skip-revision-history") !== "false"; } catch (error) { console.error("Không đọc được tuỳ chọn Revision History:", error); }
try { setLanguage(localStorage.getItem("dhr-lang") || "vi"); } catch (error) { console.error("Không đọc được ngôn ngữ:", error); }
// Tên nguồn giữ dạng tiếng Anh ở cả hai ngôn ngữ.
const sourceKinds = [
  ["text", "Text"], ["number", "Number"], ["batch", "Batch"], ["sub_batch", "Sub-Batch"], ["sub_batch_text", "Sub-Batch (text)"],
  ["mixing_batch", "Mixing Batch"], ["batch_quantity", "Batch Quantity"], ["sub_batch_quantity", "Sub-Batch Quantity"], ["sub_batch_count", "Sub-Batch Count"],
  ["min_sub_batch_quantity", "Min Sub-Batch Quantity"], ["max_sub_batch_quantity", "Max Sub-Batch Quantity"],
  ["issue_date", "Issue Date"], ["manufacturing_date", "Manufacturing Date"], ["expiry_date", "Expiry Date"], ["formula", "Formulas"],
  ["custom", "Custom"], ["sku_revision", "SKU Revision"], ["line", "Line"],
  ["solution_quantity", "Solution Quantity"], ["water_quantity", "Water Quantity"],
  ["alu_label", "Alu Label"], ["carton_label", "Carton Label"],
];
const isSolutionKind = (kind) => kind === "solution_quantity" || kind === "water_quantity";
// Nguồn mặc định dùng được làm token {Tên} trong giá trị tùy chỉnh (giống TOKEN_SOURCES trong config.rs).
const tokenSources = sourceKinds.filter(([kind]) => !["text", "number", "formula", "custom"].includes(kind) && !isSolutionKind(kind));
// Token dung dịch {Solution X} / {Water X} (giống SOLUTION_TOKENS trong config.rs).
const solutionTokens = [["Solution", "solution_quantity"], ["Water", "water_quantity"]];
const isSublotKind = (kind) => ["sub_batch", "sub_batch_text", "sub_batch_quantity"].includes(kind);
const hasValue = (kind) => kind === "text" || kind === "number" || kind === "formula" || kind === "custom" || isSolutionKind(kind);
// Loại tham số của nguồn; đổi nguồn sang loại khác thì xóa giá trị cũ.
const argumentType = (kind) => kind === "custom" ? "custom" : isSolutionKind(kind) ? "solution" : hasValue(kind) ? "value" : "none";
const sameName = (a, b) => String(a ?? "").trim().toLowerCase() === String(b ?? "").trim().toLowerCase();
const tokensOf = (expression) => [...String(expression ?? "").matchAll(/\{([^{}]+)\}/g)].map((match) => match[1].trim()).filter(Boolean);
const tokenKind = (name) => tokenSources.find(([, label]) => sameName(label, name))?.[0] ?? null;
function customValue(name) { return state.settings.custom_values.find((c) => sameName(c.name, name)); }
function solutionNames() { return (state.settings.solutions?.buffers || []).map((b) => b.solution).filter((name) => String(name ?? "").trim()); }
const hasSolution = (name) => solutionNames().some((n) => sameName(n, name));
// Nguồn ứng với token (giống token_source trong config.rs): [kind, tham số] hoặc null.
function tokenSource(name) {
  const kind = tokenKind(name);
  if (kind) return [kind, ""];
  const text = String(name ?? "").trim();
  for (const [prefix, solutionKind] of solutionTokens) {
    const rest = text.slice(prefix.length);
    if (text.slice(0, prefix.length).toLowerCase() === prefix.toLowerCase() && /^\s/.test(rest) && rest.trim()) return [solutionKind, rest.trim()];
  }
  return null;
}
// Token hợp lệ: nguồn mặc định, hoặc token dung dịch với dung dịch đã khai báo.
const knownToken = (name) => { const source = tokenSource(name); return Boolean(source) && (!isSolutionKind(source[0]) || hasSolution(source[1])); };
// Giá trị tùy chỉnh có dùng (trực tiếp hoặc lồng) nguồn sub-batch không.
function customNeedsSublot(name, stack = []) {
  const custom = customValue(name);
  if (!custom || stack.some((n) => sameName(n, custom.name))) return false;
  return tokensOf(custom.expression).some((token) => {
    const source = tokenSource(token);
    return source ? isSublotKind(source[0]) : customNeedsSublot(token, [...stack, custom.name]);
  });
}
const needsSublot = (m) => isSublotKind(m.kind) || (m.kind === "custom" && customNeedsSublot(m.argument));
let toastTimer;

function toast(message, error = false) {
  const node = $("#toast");
  node.textContent = String(message);
  node.classList.toggle("error", error);
  node.hidden = false;
  clearTimeout(toastTimer);
  toastTimer = setTimeout(() => { node.hidden = true; }, error ? 10000 : 4000);
}

function dialog(title, description, fields, action) {
  const node = $("#dialog");
  $("#dialog-title").textContent = title;
  $("#dialog-description").textContent = description;
  $("#dialog-error").textContent = "";
  const container = $("#dialog-fields");
  container.replaceChildren();
  for (const field of fields) {
    if (field.type === "heading") {
      const heading = document.createElement("strong");
      heading.className = "dialog-heading";
      heading.textContent = field.label;
      container.append(heading);
      continue;
    }
    const label = document.createElement("label");
    if (field.type === "checkbox") {
      label.className = "check";
      const input = document.createElement("input");
      input.type = "checkbox";
      input.name = field.name;
      input.checked = Boolean(field.checked);
      label.append(input, ` ${field.label}`);
      container.append(label);
      continue;
    }
    label.className = "field";
    label.textContent = field.label;
    let input;
    if (field.options) {
      input = document.createElement("select");
      for (const [value, text] of field.options) {
        const option = document.createElement("option");
        option.value = value;
        option.textContent = text;
        option.selected = value === field.value;
        input.append(option);
      }
    } else {
      input = document.createElement("input");
      input.value = field.value || "";
      input.placeholder = field.placeholder || "";
    }
    input.name = field.name;
    input.required = field.required !== false;
    label.append(input);
    container.append(label);
  }
  $("#dialog-form").onsubmit = async (event) => {
    event.preventDefault();
    const data = Object.fromEntries(new FormData(event.currentTarget).entries());
    const buttons = event.currentTarget.querySelectorAll("button");
    buttons.forEach((button) => { button.disabled = true; });
    try {
      await action(data);
      node.close();
      render();
    } catch (error) {
      $("#dialog-error").textContent = String(error);
    } finally {
      buttons.forEach((button) => { button.disabled = false; });
      render();
    }
  };
  node.showModal();
  container.querySelector("input, select")?.focus();
}
$("#dialog-cancel").addEventListener("click", () => $("#dialog").close());

function markDirty() {
  state.dirty = true;
  state.preview = null;
  state.printResult = null;
  const badge = $("#dirty-badge");
  if (badge) badge.textContent = t("admin.unsaved");
}

function navigate(page) {
  state.page = page;
  if (page === "versions") state.versionTables = { sku: null, document: null };
  render();
  $("#content").focus({ preventScroll: true });
  window.scrollTo(0, 0);
}

function heading(kicker, title, description, actions = "") {
  return `<div class="page-head"><div><div class="eyebrow">${e(kicker)}</div><h1>${e(title)}${description ? infoText(description) : ""}</h1></div><div class="actions">${actions}</div></div>`;
}
// Nút "i" mở hướng dẫn: `keys` là khoá i18n (dịch lúc bấm); list = hiển thị dạng danh sách đánh số.
function infoButton(keys, list = false) {
  const value = (Array.isArray(keys) ? keys : [keys]).join("|");
  return `<button type="button" class="info-btn" data-action="info" data-info="${e(value)}" ${list ? "data-info-list" : ""} aria-label="${e(t("common.info"))}" title="${e(t("common.info"))}">i</button>`;
}
// Nút "i" với nội dung có sẵn; copy = kèm nút sao chép (vd biểu thức giá trị tùy chỉnh).
function infoText(text, copy = false) {
  return `<button type="button" class="info-btn" data-action="info" data-info-raw="${e(text)}" ${copy ? "data-info-copy" : ""} aria-label="${e(t("common.info"))}" title="${e(t("common.info"))}">i</button>`;
}
// Khu vực hai cột Quản trị vừa khít cửa sổ; mỗi cột có thanh cuộn riêng.
function fitLayout() {
  fitScrollTables();
  const layout = document.querySelector(".admin-layout");
  if (!layout) return;
  layout.style.setProperty("--layout-top", `${Math.max(0, layout.getBoundingClientRect().top + window.scrollY)}px`);
  layout.style.setProperty("--layout-extra", "0px");
  // Trừ phần còn lại bên dưới (lề, footer) để cả trang không phải cuộn.
  const extra = document.documentElement.scrollHeight - window.innerHeight;
  if (extra > 0) layout.style.setProperty("--layout-extra", `${extra}px`);
}
// Bảng cuộn (vd Quản lý phiên bản) cao vừa phần còn lại của cửa sổ.
function fitScrollTables() {
  document.querySelectorAll(".table-scroll").forEach((box) => {
    box.style.maxHeight = "";
    const top = box.getBoundingClientRect().top + window.scrollY;
    const below = document.documentElement.scrollHeight - (top + box.offsetHeight);
    box.style.maxHeight = `${Math.max(240, window.innerHeight - top - below)}px`;
  });
}
function closeInfo() { $("#info-pop")?.remove(); }
function showInfo(node) {
  const open = $("#info-pop");
  if (open?.anchor === node) { closeInfo(); return; }
  closeInfo();
  const pop = document.createElement("div");
  pop.id = "info-pop"; pop.className = "info-pop"; pop.setAttribute("role", "dialog"); pop.anchor = node;
  if (node.dataset.infoRaw !== undefined) {
    const raw = node.dataset.infoRaw;
    pop.innerHTML = node.hasAttribute("data-info-copy")
      ? `<div class="info-code"><code>${e(raw || "—")}</code>${raw ? `<button type="button" class="button secondary small" data-action="copy-text" data-copy="${e(raw)}" title="${e(t("common.copy"))}">⧉ ${e(t("common.copy"))}</button>` : ""}</div>`
      : `<p>${e(raw)}</p>`;
  } else {
    const parts = node.dataset.info.split("|").map((key) => t(key));
    pop.innerHTML = node.hasAttribute("data-info-list") ? `<ol>${parts.map((p) => `<li>${e(p)}</li>`).join("")}</ol>` : parts.map((p) => `<p>${e(p)}</p>`).join("");
  }
  document.body.append(pop);
  const rect = node.getBoundingClientRect();
  const left = Math.max(8, Math.min(rect.left, window.innerWidth - pop.offsetWidth - 16));
  const below = rect.bottom + 6 + pop.offsetHeight < window.innerHeight;
  pop.style.left = `${left + window.scrollX}px`;
  pop.style.top = `${(below ? rect.bottom + 6 : Math.max(8, rect.top - pop.offsetHeight - 6)) + window.scrollY}px`;
}
async function copyText(text) {
  try { await navigator.clipboard.writeText(text); } catch {
    const area = document.createElement("textarea");
    area.value = text; document.body.append(area); area.select(); document.execCommand("copy"); area.remove();
  }
  toast(t("common.copied"));
}
// Giới hạn chiều cao danh sách `.scroll-list[data-rows=N]` vừa N mục, phần còn lại cuộn.
function fitLists(root = document) {
  // data-fit: danh sách co giãn theo chiều cao cột, cắt ở mục cuối cùng hiển thị trọn vẹn.
  root.querySelectorAll(".scroll-list[data-fit]").forEach((list) => {
    list.style.maxHeight = "";
    const items = [...list.children];
    const room = list.clientHeight;
    let fit = items.filter((item) => item.offsetTop + item.offsetHeight <= room + 1).pop();
    if (!fit && items.length) fit = items[0];
    if (fit && items.length && list.scrollHeight > room + 1) list.style.maxHeight = `${fit.offsetTop + fit.offsetHeight + 2}px`;
  });
  root.querySelectorAll(".scroll-list[data-rows]").forEach((list) => {
    const rows = Number(list.dataset.rows);
    const items = list.children;
    if (items.length <= rows) { list.style.maxHeight = ""; return; }
    const last = items[rows - 1];
    list.style.maxHeight = `${last.offsetTop + last.offsetHeight + 4}px`;
  });
}
function button(label, action, style = "secondary", extra = "") {
  return `<button type="button" class="button ${style}" data-action="${e(action)}" ${extra}>${e(label)}</button>`;
}
function empty(title, detail, icon = "▤") {
  return `<div class="empty"><div class="empty-icon">${e(icon)}</div><strong>${e(title)}</strong><p>${e(detail)}</p></div>`;
}
function table(headers, rows, emptyText) {
  if (!rows.length) return empty(emptyText, t("common.emptyDetail"));
  return `<div class="table-wrap"><table><thead><tr>${headers.map((h) => `<th>${e(h)}</th>`).join("")}</tr></thead><tbody>${rows.join("")}</tbody></table></div>`;
}
function metric(label, number, detail, icon) {
  return `<div class="card"><div class="metric-label">${e(label)}<span class="metric-icon">${e(icon)}</span></div><div class="metric-value">${e(number)}</div><div class="metric-caption">${e(detail)}</div></div>`;
}
function selectedSku() { return state.settings.skus[state.sku]; }
function selectedDoc() { return selectedSku()?.documents[state.doc]; }
function selectedVersion() { return selectedDoc()?.versions[state.version]; }
function selectedFamily() { return state.settings.families[state.family]; }
const isRevisionHistory = (name) => /^\s*revision history/i.test(name);
function visibleSheets(sheets) {
  return state.skipRevisionHistory ? sheets.filter((name) => !isRevisionHistory(name)) : sheets;
}
function templateSheets(version) {
  const entry = version?.template ? state.templateSheets[version.template] : null;
  return Array.isArray(entry) ? visibleSheets(entry) : null;
}
function loadTemplateSheets(path) {
  if (!path || path in state.templateSheets) return;
  state.templateSheets[path] = "loading";
  invoke("template_sheets", { path })
    .then((sheets) => { state.templateSheets[path] = sheets; })
    .catch((error) => { state.templateSheets[path] = { error: String(error) }; })
    .finally(() => { if (state.page === "admin") render(); });
}
function sheetControl(sheets, attrs, value, label) {
  if (!sheets) return `<input ${attrs} value="${e(value)}" aria-label="${e(label)}">`;
  const missing = value && !sheets.includes(value);
  return `<select ${attrs} aria-label="${e(label)}" class="${missing ? "invalid" : ""}"><option value="">${e(t("sheet.choose"))}</option>${missing ? `<option value="${e(value)}" selected>${e(t("sheet.missing", { name: value }))}</option>` : ""}${sheets.map((name) => `<option value="${e(name)}" ${name === value ? "selected" : ""}>${e(name)}</option>`).join("")}</select>`;
}
// Khoảng sub-batch của sheet [đầu, cuối] (từ 0); null = sheet chung.
function sublotRange(sheet) { return sheet?.sublot_index == null ? null : [sheet.sublot_index, sheet.sublot_last ?? sheet.sublot_index]; }
function sublotText(sheet) {
  const range = sublotRange(sheet);
  return !range ? "" : range[0] === range[1] ? String(range[0] + 1) : `${range[0] + 1}-${range[1] + 1}`;
}
// Đọc "3" hoặc "1-4" người dùng nhập; trống = sheet chung.
function parseSublots(text) {
  const value = String(text).trim();
  if (!value) return { sublot_index: null, sublot_last: null };
  const match = /^(\d{1,4})(?:\s*[-–]\s*(\d{1,4}))?$/.exec(value);
  const first = Number(match?.[1]), last = Number(match?.[2] ?? match?.[1]);
  if (!match || first < 1 || last < first) throw t("sheets.badSublot", { value });
  return { sublot_index: first - 1, sublot_last: last > first ? last - 1 : null };
}
// Sao chép ánh xạ của sheet nguồn sang các sheet đích (thay thế ánh xạ cũ của sheet đích).
// Nguồn sub-batch nhận sub của sheet đích trong "Worksheet cần in", giữ vị trí tương đối
// khi một sheet chứa nhiều sub. Sheet nhiều sub phải được nhập khoảng trước, không tự gán.
function copyMappings(v, source, targets, autoAssign) {
  const warnings = [];
  const sourceMappings = v.mappings.filter((m) => m.sheet === source);
  const sourceNeedsSublot = sourceMappings.some(needsSublot);
  const rangeOf = (name) => sublotRange(v.sheets.find((s) => s.name === name));
  const length = (range) => range[1] - range[0] + 1;
  const used = new Set(sourceMappings.filter((m) => needsSublot(m) && m.sublot_index !== null).map((m) => m.sublot_index));
  let from = rangeOf(source);
  if (!from && used.size > 1) throw t("copy.needRange", { name: source });
  const grouped = Boolean(from) && length(from) > 1;
  let assigned = 0;
  if (autoAssign && sourceNeedsSublot && !grouped) {
    const taken = new Set(v.sheets.flatMap((s) => { const r = sublotRange(s); return r ? Array.from({ length: length(r) }, (_, i) => r[0] + i) : []; }));
    for (const sheet of v.sheets) {
      if (sheet.sublot_index !== null || !(sheet.name === source || targets.includes(sheet.name))) continue;
      let index = 0;
      while (taken.has(index)) index++;
      sheet.sublot_index = index; sheet.sublot_last = null; taken.add(index); assigned++;
    }
    const highest = Math.max(...v.sheets.map((s) => (sublotRange(s)?.[1] ?? -1) + 1));
    if (v.max_sublots === null || v.max_sublots < highest) v.max_sublots = highest;
    from = rangeOf(source);
  }
  const done = [];
  const copies = [];
  for (const target of v.sheets.map((s) => s.name).filter((name) => targets.includes(name))) {
    const to = rangeOf(target);
    if (sourceNeedsSublot && (grouped || (to && length(to) > 1)) && (!to || !from || length(to) !== length(from))) {
      warnings.push(t("copy.warnRange", { name: target }));
      continue;
    }
    if (sourceNeedsSublot && !to) warnings.push(t("copy.warnUnassigned", { name: target }));
    const place = (m) => !needsSublot(m) ? null : grouped ? (m.sublot_index === null ? null : m.sublot_index - from[0] + to[0]) : (to ? to[0] : m.sublot_index);
    for (const m of sourceMappings) copies.push({ ...m, sheet: target, sublot_index: place(m) });
    done.push(target);
  }
  if (!done.length) throw warnings.join("; ");
  if (sourceNeedsSublot && from && !grouped) {
    for (const m of sourceMappings) if (needsSublot(m)) m.sublot_index = from[0];
  }
  const kept = v.mappings.filter((m) => !done.includes(m.sheet));
  const insertAt = kept.reduce((last, m, i) => (m.sheet === source ? i + 1 : last), kept.length);
  v.mappings = [...kept.slice(0, insertAt), ...copies, ...kept.slice(insertAt)];
  return { copied: copies.length, sheets: done.length, assigned, warnings };
}
// Tên file template (không đuôi) phải là mã tài liệu hoặc bắt đầu bằng "<mã>_" (giống jobs.rs).
function templateStem(path) { return String(path || "").split(/[\\/]/).pop().replace(/\.[^.]*$/, ""); }
function templateMatches(path, number) {
  const stem = templateStem(path);
  return stem === number || stem.startsWith(`${number}_`);
}
function retargetPath(path, oldNumber, newNumber, options) {
  let next = path || "";
  if (!next) return next;
  if (options.replaceNumber && oldNumber && oldNumber !== newNumber) next = next.split(oldNumber).join(newNumber);
  if (options.find) next = next.split(options.find).join(options.replace || "");
  return next;
}
// Sao chép tài liệu (kèm version, template, worksheet, ánh xạ) với mã mới.
// scope: "active" = version hiện hành (không có thì lấy tất cả), "selected" = version selectedIndex, "all".
function cloneDocument(doc, number, name, scope, selectedIndex, options) {
  const copy = structuredClone(doc);
  copy.number = number; copy.name = name;
  if (scope === "active") {
    const active = copy.versions.filter((v) => v.version && v.version === doc.active_version);
    if (active.length) copy.versions = active;
  } else if (scope === "selected" && copy.versions[selectedIndex]) {
    copy.versions = [copy.versions[selectedIndex]];
  }
  if (!copy.versions.some((v) => v.version && v.version === copy.active_version)) {
    copy.active_version = copy.versions.length === 1 ? copy.versions[0].version : "";
  }
  for (const v of copy.versions) {
    const template = retargetPath(v.template, doc.number, number, options);
    if (template !== v.template) clearPageCounts(v);
    v.template = template;
  }
  return copy;
}
// Chuyển template của mọi tài liệu/version trong SKU sang thư mục mới, giữ nguyên tên file.
function relinkTemplates(sku, folder, files) {
  const base = folder.replace(/[\\/]+$/, "");
  let updated = 0;
  const missing = [];
  for (const doc of sku.documents) {
    for (const v of doc.versions) {
      if (!v.template) continue;
      const name = v.template.split(/[\\/]/).pop();
      const found = files.find((file) => file.toLowerCase() === name.toLowerCase());
      if (!found) { missing.push(`${doc.number} ${v.version || "—"}: ${name}`); continue; }
      const next = `${base}\\${found}`;
      if (next !== v.template) { delete state.templateSheets[v.template]; v.template = next; updated++; }
    }
  }
  return { updated, missing };
}
function pathOptions(data) {
  return { replaceNumber: Boolean(data.replaceNumber), find: data.find || "", replace: data.replace || "" };
}
function pathFields() {
  return [
    { type: "checkbox", name: "replaceNumber", checked: true, label: t("clone.replaceNumber") },
    { name: "find", label: t("clone.find"), required: false, placeholder: t("clone.findPlaceholder") },
    { name: "replace", label: t("clone.replace"), required: false },
  ];
}
function mismatchCount(docs) {
  return docs.reduce((sum, d) => sum + d.versions.filter((v) => v.template && !templateMatches(v.template, d.number)).length, 0);
}
function templateStatus(version) {
  const entry = version.template ? state.templateSheets[version.template] : null;
  if (entry === "loading") return t("version.sheetsLoading");
  if (Array.isArray(entry)) {
    const shown = visibleSheets(entry);
    return t("version.sheetsList", { count: shown.length, names: shown.join(", ") }) + (shown.length < entry.length ? t("version.sheetsSkipped") : "");
  }
  if (entry?.error) return t("version.sheetsError", { error: entry.error });
  return "";
}
// Thiết lập trang in (giống PageSetup trong config.rs); null = theo template.
const papers = [["a4", "A4"], ["a3", "A3"], ["a5", "A5"], ["letter", "Letter"], ["legal", "Legal"]];
const emptyPage = () => ({ print_area: "", orientation: "", paper: "", fit: "", scale: null, fit_wide: null, fit_tall: null, row_breaks: [], col_breaks: [] });
function isEmptyPage(page) {
  return !page || (!page.print_area && !page.orientation && !page.paper && !page.fit && !page.row_breaks?.length && !page.col_breaks?.length);
}
function pageSummary(page) {
  if (isEmptyPage(page)) return t("page.template");
  const parts = [];
  if (page.print_area) parts.push(page.print_area);
  if (page.fit === "scale") parts.push(`${page.scale}%`);
  if (page.fit === "pages") parts.push(t("page.fitSummary", { wide: page.fit_wide ?? t("page.auto"), tall: page.fit_tall ?? t("page.auto") }));
  if (page.orientation) parts.push(t(`page.${page.orientation}`));
  if (page.paper) parts.push(papers.find(([value]) => value === page.paper)?.[1] || page.paper);
  if (page.row_breaks?.length) parts.push(t("page.rowBreaksSummary", { rows: page.row_breaks.join(", ") }));
  if (page.col_breaks?.length) parts.push(t("page.colBreaksSummary", { cols: page.col_breaks.join(", ") }));
  return parts.join(" · ");
}
function columnNumber(letters) {
  return /^[A-Za-z]{1,3}$/.test(letters) ? [...letters.toUpperCase()].reduce((n, c) => n * 26 + c.charCodeAt(0) - 64, 0) : 0;
}
function validArea(value) {
  const cell = (text) => {
    const match = /^([A-Z]{1,3})([1-9]\d{0,6})$/.exec(text);
    return Boolean(match) && columnNumber(match[1]) <= 16384 && Number(match[2]) <= 1048576;
  };
  const parts = value.split(":");
  return parts.length <= 2 && parts.every(cell);
}
// Đọc dữ liệu dialog thành PageSetup; ném lỗi đã dịch nếu không hợp lệ.
function parsePageSetup(data) {
  const integer = (value, min, max, label) => {
    const text = String(value ?? "").trim();
    if (!text) return null;
    const n = Number(text);
    if (!Number.isInteger(n) || n < min || n > max) throw t("page.invalidNumber", { label, min, max });
    return n;
  };
  const list = (value) => String(value ?? "").split(/[\s,;]+/).map((x) => x.trim()).filter(Boolean);
  const page = emptyPage();
  page.print_area = String(data.print_area || "").trim().replace(/\$/g, "").toUpperCase();
  if (page.print_area && !validArea(page.print_area)) throw t("page.invalidArea");
  page.orientation = data.orientation || "";
  page.paper = data.paper || "";
  page.fit = data.fit || "";
  if (page.fit === "scale") {
    page.scale = integer(data.scale, 10, 400, t("page.scale"));
    if (page.scale === null) throw t("page.invalidNumber", { label: t("page.scale"), min: 10, max: 400 });
  }
  if (page.fit === "pages") {
    page.fit_wide = integer(data.fit_wide, 1, 100, t("page.wide"));
    page.fit_tall = integer(data.fit_tall, 1, 100, t("page.tall"));
    if (page.fit_wide === null && page.fit_tall === null) throw t("page.needPages");
  }
  page.row_breaks = [...new Set(list(data.row_breaks).map((x) => integer(x, 2, 1048576, t("page.rowBreaks"))))].sort((a, b) => a - b);
  const columns = [...new Set(list(data.col_breaks).map((x) => x.toUpperCase()))];
  if (columns.some((c) => columnNumber(c) < 2 || columnNumber(c) > 16384)) throw t("page.invalidColumns");
  page.col_breaks = columns.sort((a, b) => columnNumber(a) - columnNumber(b));
  return isEmptyPage(page) ? null : page;
}
function selectOptions(items, current, placeholder = null) {
  const first = placeholder === null ? "" : `<option value="">${e(placeholder)}</option>`;
  return first + items.map(([value, label]) => `<option value="${e(value)}" ${value === current ? "selected" : ""}>${e(label)}</option>`).join("");
}
function field(label, scope, fieldName, value, options = {}) {
  const attrs = `data-scope="${e(scope)}" data-field="${e(fieldName)}"`;
  const control = options.options
    ? `<select ${attrs}>${selectOptions(options.options, value, options.placeholder ?? null)}</select>`
    : options.textarea
      ? `<textarea ${attrs} rows="${options.rows || 3}" placeholder="${e(options.placeholder || "")}">${e(value)}</textarea>`
      : `<input ${attrs} type="${e(options.type || "text")}" value="${e(value)}" placeholder="${e(options.placeholder || "")}" ${options.min !== undefined ? `min="${options.min}"` : ""} ${options.readonly ? "readonly" : ""}>`;
  return `<label class="field ${options.wide ? "wide" : ""}">${e(label)}${control}</label>`;
}

function targetValue() {
  return state.target === "pdf" ? { kind: "pdf" } : { kind: "printer", name: state.target.slice("printer:".length) };
}
function loadPrinters(force = false) {
  if (!invoke || (state.printers === "loading") || (state.printers && !force)) return;
  state.printers = "loading"; state.printersError = "";
  invoke("list_printers")
    .then((printers) => { state.printers = printers; })
    .catch((error) => { state.printers = []; state.printersError = String(error); })
    .finally(() => { if (state.page === "queue") render(); });
}
// Danh sách máy in dạng [giá trị "printer:<tên>", nhãn].
function printerOptions() {
  const printers = Array.isArray(state.printers) ? state.printers : [];
  const fallback = printers.find((p) => p.default);
  return [["printer:", `${t("queue.defaultPrinter")}${fallback ? ` (${fallback.name})` : ""}`]]
    .concat(printers.map((p) => [`printer:${p.name}`, `${p.name}${p.default ? t("queue.isDefault") : ""}${p.virtual ? t("queue.isVirtual") : ""}`]));
}
// Máy in chọn để in sau khi xuất PDF là máy in ảo (không in tự động được).
function pdfPrinterVirtual() {
  const printers = Array.isArray(state.printers) ? state.printers : [];
  const name = state.pdfPrinter.slice("printer:".length);
  const printer = name ? printers.find((p) => p.name === name) : printers.find((p) => p.default);
  return Boolean(printer?.virtual);
}
function targetCard() {
  loadPrinters();
  const options = printerOptions().concat([["pdf", t("queue.pdf")]]);
  if (!options.some(([value]) => value === state.target)) options.splice(1, 0, [state.target, t("queue.notFound", { name: state.target.slice("printer:".length) })]);
  const note = state.target === "pdf" ? `<div class="banner info">${e(t("queue.pdfNote"))}</div>` : "";
  return `<div class="card"><div class="card-heading"><div><h2>${e(t("queue.targetTitle"))}${infoButton("queue.targetText")}</h2></div>${button(state.printers === "loading" ? t("queue.loading") : t("queue.refresh"), "reload-printers", "secondary small", state.printers === "loading" ? "disabled" : "")}</div>
    <label class="field">${e(t("queue.sendTo"))}<select data-scope="selection" data-field="target">${selectOptions(options, state.target)}</select></label>
    ${state.printersError ? `<div class="banner error">${e(state.printersError)}</div>` : ""}${note}</div>`;
}

// ------------------------------------------------------------- Windchill
const stepActions = () => [["open", t("auto.actOpen")], ["input", t("auto.actInput")], ["click", t("auto.actClick")], ["enter", t("auto.actEnter")], ["wait", t("auto.actWait")], ["download", t("auto.actDownload")], ["delay", t("auto.actDelay")], ["close", t("auto.actClose")]];
const needsElement = (action) => ["input", "click", "enter", "wait", "download"].includes(action);
const needsValue = (action) => ["open", "input", "delay"].includes(action);
function automation() { return state.settings.automation; }
function scriptUrl(script) { return script.url || script.steps.find((s) => s.action === "open")?.value || ""; }
function anyScriptUrl() { const a = automation(); return scriptUrl(a.sku_check) || scriptUrl(a.doc_check) || scriptUrl(a.download); }
const defaultColumns = () => ({ number: "Number", version: "Version", state: "State", states: ["Released"] });
// Loại dữ liệu phiên bản ↔ script kiểm tra ↔ tab xem dữ liệu.
const versionKinds = ["sku", "document"];
const checkScript = { sku: "sku_check", document: "doc_check" };
const kindLabel = (kind) => t(kind === "sku" ? "ver.kindSku" : "ver.kindDoc");
// Cấu hình đã lưu (backend chạy theo cấu hình đã lưu, không theo bản đang sửa).
function savedAutomation() { return state.persistedSettings.automation || {}; }
function configuredKinds() { const a = savedAutomation(); return versionKinds.filter((kind) => a[checkScript[kind]]?.steps?.length); }
function updateMode() { return savedAutomation().update?.mode || "manual_all"; }
// Bộ chọn mà app hiểu từ element đã dán (gọi backend, lưu tạm theo chuỗi element).
function compiledLine(element) {
  if (!element.trim()) return "";
  const entry = state.compiled[element];
  if (entry === undefined) {
    state.compiled[element] = "loading";
    invoke("compile_locator", { element })
      .then((locator) => { state.compiled[element] = locator; })
      .catch((error) => { state.compiled[element] = { error: String(error) }; })
      .finally(() => { if (state.page === "admin" && state.tab === "windchill") render(); });
    return "";
  }
  if (entry === "loading") return "";
  if (entry.error) return `<div class="compiled error">${e(entry.error)}</div>`;
  return `<div class="compiled"><span>${e(t("auto.understood"))}</span> <code>${e(entry.kind.toUpperCase())} ${e(entry.value)}</code>${entry.note ? `<div class="compiled warn">${e(entry.note)}</div>` : ""}</div>`;
}
function stepRow(kind, step, index, count) {
  const attrs = (field) => `data-scope="step" data-script="${kind}" data-index="${index}" data-field="${field}"`;
  const placeholder = step.action === "open" ? "https://…" : step.action === "delay" ? t("auto.seconds") : step.action === "input" ? (kind === "download" ? "{Số Tài liệu}" : "{SKU}") : "—";
  // Chỉ hiện ô Element/Giá trị khi loại thao tác dùng tới (dữ liệu cũ vẫn giữ trong cấu hình).
  const withElement = needsElement(step.action);
  const none = `<span class="muted">—</span>`;
  return `<tr>
    <td class="step-no">${index + 1}</td>
    <td><input ${attrs("label")} value="${e(step.label)}" placeholder="${e(t("auto.labelPlaceholder"))}" aria-label="${e(t("auto.label"))}"></td>
    <td><select ${attrs("action")} aria-label="${e(t("auto.action"))}">${selectOptions(stepActions(), step.action)}</select></td>
    <td class="step-element">${withElement ? `<textarea ${attrs("element")} rows="2" class="code" placeholder="${e(t("auto.elementPlaceholder"))}" aria-label="Element">${e(step.element)}</textarea>${compiledLine(step.element)}` : none}</td>
    <td>${needsValue(step.action) ? `<input ${attrs("value")} value="${e(step.value)}" placeholder="${e(placeholder)}" aria-label="${e(t("auto.value"))}">` : none}</td>
    <td><div class="step-actions">${button("↑", "step-up", "secondary small", `data-script="${kind}" data-index="${index}" ${index ? "" : "disabled"} title="${e(t("auto.up"))}"`)}${button("↓", "step-down", "secondary small", `data-script="${kind}" data-index="${index}" ${index < count - 1 ? "" : "disabled"} title="${e(t("auto.down"))}"`)}${withElement ? button(t("auto.find"), "step-find", "secondary small", `data-script="${kind}" data-index="${index}" ${step.element.trim() ? "" : "disabled"}`) : ""}${button(t("common.delete"), "step-remove", "danger small", `data-script="${kind}" data-index="${index}"`)}</div></td></tr>`;
}
const scriptTitles = { sku_check: ["auto.skuCheckTitle", "auto.skuCheckText"], doc_check: ["auto.docCheckTitle", "auto.docCheckText"], download: ["auto.downloadTitle", "auto.downloadText"] };
function scriptCard(kind) {
  const script = automation()[kind];
  const check = kind !== "download";
  const scoped = (html) => html.replace('data-scope="script"', `data-scope="script" data-script="${kind}"`);
  const repeat = check ? scoped(field(t("auto.repeat"), "script", "repeat", script.repeat || "once", { options: [["once", t("auto.repeatOnce")], ["sku", t("auto.repeatSku")], ["document", t("auto.repeatDoc")]] }))
    : `<label class="field"><span>${e(t("dl.mode"))}${infoButton(["dl.modeAutoHelp", "dl.modeManualHelp"])}</span><select data-scope="automation" data-field="download_mode">${selectOptions([["auto", t("dl.modeAuto")], ["manual", t("dl.modeManual")]], automation().download_mode || "auto")}</select></label>`;
  const steps = `<div class="section-title"><h3>${e(t("auto.stepsTitle"))}${infoButton(check ? "auto.checkVars" : "auto.downloadVars")}</h3></div>
    <div class="steps-table">${table(["#", t("auto.label"), t("auto.action"), "Element", t("auto.value"), ""], script.steps.map((step, index) => stepRow(kind, step, index, script.steps.length)), t("auto.noSteps"))}</div>
    <div class="table-footer-actions">${button(t("auto.addStep"), "step-add", "secondary small", `data-script="${kind}"`)}</div>`;
  let columnsBlock = "";
  if (check) {
    const columns = script.columns || defaultColumns();
    const col = (label, key, value, placeholder) => `<label class="field">${e(label)}<input data-scope="columns" data-script="${kind}" data-field="${key}" value="${e(value)}" placeholder="${e(placeholder)}"></label>`;
    columnsBlock = `<div class="section-title"><h3>${e(t("auto.columnsTitle"))}${infoButton("auto.columnsText")}</h3></div>
    <div class="form-grid four">${col(t("auto.colNumber"), "number", columns.number, "Number")}${col(t("auto.colVersion"), "version", columns.version, "Version")}${col(t("auto.colState"), "state", columns.state, "State")}${col(t("auto.colStates"), "states", columns.states.join(", "), "Released")}</div>`;
  }
  const [title, text] = scriptTitles[kind];
  return `<div class="card"><div class="card-heading"><div><h2>${e(t(title))}${infoButton(text)}</h2></div><div class="actions">${button(t("auto.test"), "script-test", "secondary small", `data-script="${kind}" ${script.steps.length ? "" : "disabled"}`)}</div></div>
    <div class="form-grid two">${scoped(field(t("auto.url"), "script", "url", script.url, { placeholder: "https://…/Windchill/app/" }))}${repeat}</div>
    ${steps}${columnsBlock}</div>`;
}
function updatePolicyCard() {
  const policy = automation().update || { mode: "manual_all", times: [] };
  const modes = [["manual_all", t("upd.manualAll")], ["manual_each", t("upd.manualEach")], ["auto_startup", t("upd.autoStartup")], ["auto_schedule", t("upd.autoSchedule")]];
  const times = policy.mode === "auto_schedule" ? `<label class="field">${e(t("upd.times"))}<input data-scope="update" data-field="times" value="${e((policy.times || []).join(", "))}" placeholder="07:30, 13:00"></label>` : "";
  return `<div class="card"><div class="card-heading"><div><h2>${e(t("upd.title"))}${infoButton("upd.text")}</h2></div></div>
    <div class="form-grid two"><label class="field"><span>${e(t("upd.mode"))}${infoButton(`upd.help_${policy.mode}`)}</span><select data-scope="update" data-field="mode">${selectOptions(modes, policy.mode)}</select></label>${times}</div>
    <div class="form-grid two"><label class="field wide">${e(t("auto.exportFolder"))}<span class="input-with-button"><input data-scope="automation" data-field="export_folder" value="${e(automation().export_folder || "")}" placeholder="${e(t("auto.exportFolderDefault"))}">${button(t("auto.pickFolder"), "pick-export-folder", "secondary small")}</span></label></div></div>`;
}
function statusInfo(status) {
  return status?.fetched_at ? t("ver.status", { at: status.fetched_at, count: status.count, source: status.source === "file" ? t("ver.sourceFile") : t("ver.sourceAuto") }) : t("ver.none");
}
const updatedToday = (status) => Boolean(status?.fetched_at?.startsWith(new Date().toLocaleDateString("sv-SE")));
function versionCard() {
  const statuses = state.versionStatus || {};
  const configured = configuredKinds();
  const kinds = versionKinds.filter((kind) => configured.includes(kind) || statuses[kind]?.fetched_at);
  if (!kinds.length) return "";
  const mode = updateMode();
  const busy = state.automationRunning ? "disabled" : "";
  const lines = kinds.map((kind) => {
    const status = statuses[kind];
    const pill = updatedToday(status) ? `<span class="pill">${e(t("ver.fresh"))}</span>` : `<span class="pill warn">${e(t("ver.stale"))}</span>`;
    const update = mode === "manual_each" ? button(t("ver.updateKind", { kind: kindLabel(kind) }), "update-versions", "primary small", `data-kind="${kind}" ${configured.includes(kind) && !busy ? "" : "disabled"}`) : "";
    return `<div class="version-line"><div><strong>${e(kindLabel(kind))}</strong> ${pill}<p>${e(statusInfo(status))}</p></div><div class="actions">${update}${button(t("ver.import"), "import-versions", "secondary small", `data-kind="${kind}" ${busy}`)}</div></div>`;
  }).join("");
  let heading = "";
  if (mode === "manual_all") heading = button(t("ver.updateAll"), "update-all-versions", "primary", configured.length && !busy ? "" : "disabled");
  const policy = savedAutomation().update || {};
  const note = mode === "auto_startup" ? t("ver.autoStartupNote") : mode === "auto_schedule" ? t("ver.autoScheduleNote", { times: (policy.times || []).join(", ") }) : "";
  return `<div class="card"><div class="card-heading"><div><h2>${e(t("ver.title"))}</h2>${note ? `<p>${e(note)}</p>` : ""}</div><div class="actions">${heading}</div></div>
    <div class="version-lines">${lines}</div></div>`;
}
// Thanh tiến độ tự động hóa (ngoài #content để không bị vẽ lại).
function renderProgress() {
  let bar = $("#automation-bar");
  if (!bar) { bar = document.createElement("div"); bar.id = "automation-bar"; bar.className = "automation-bar"; bar.setAttribute("role", "status"); document.body.append(bar); }
  bar.hidden = !state.automationRunning;
  if (!state.automationRunning) return;
  const p = state.progress || {};
  const parts = [p.message || t("auto.starting")];
  if (p.steps) parts.push(t("auto.stepOf", { step: p.step, steps: p.steps }));
  if (p.rounds > 1) parts.push(t("auto.roundOf", { round: p.round, rounds: p.rounds }));
  bar.innerHTML = `<span class="spinner" aria-hidden="true"></span><span>${e(t("auto.running"))} ${e(parts.join(" · "))}</span>${button(t("auto.stop"), "automation-stop", "danger small")}`;
}
async function runAutomation(task) {
  state.automationRunning = true; state.progress = null; renderProgress(); render();
  const timer = setInterval(() => {
    invoke("automation_progress").then((progress) => { state.progress = progress; renderProgress(); }).catch(() => {});
  }, 500);
  try { return await task(); }
  finally { clearInterval(timer); state.automationRunning = false; state.progress = null; renderProgress(); render(); }
}
// Hộp thoại lựa chọn với nút tùy chỉnh; trả value của nút, "cancel" khi đóng/Esc.
// Hộp thoại nút tùy chỉnh; có `checks` ({ name, label, checked }) thì trả { action, checked: [name] }.
function choice(title, text, options, withCancel = true, checks = null) {
  return new Promise((resolve) => {
    const node = $("#dialog");
    $("#dialog-title").textContent = title;
    $("#dialog-description").textContent = text;
    $("#dialog-error").textContent = "";
    $("#dialog-fields").replaceChildren(...(checks || []).map((item) => {
      const label = document.createElement("label");
      label.className = "check";
      const input = document.createElement("input");
      input.type = "checkbox"; input.name = item.name; input.checked = item.checked !== false;
      label.append(input, ` ${item.label}`);
      return label;
    }));
    const actions = node.querySelector(".dialog-actions");
    const defaults = [...actions.children];
    defaults.forEach((b) => { b.hidden = true; });
    let result = "cancel";
    const make = (label, style, value) => {
      const b = document.createElement("button");
      b.type = "button"; b.className = `button ${style}`; b.textContent = label;
      b.addEventListener("click", () => { result = value; node.close(); });
      return b;
    };
    const added = [...(withCancel ? [make(t("common.cancel"), "secondary", "cancel")] : []), ...options.map(([value, label], i) => make(label, i === options.length - 1 ? "primary" : "secondary", value))];
    actions.append(...added);
    $("#dialog-form").onsubmit = (event) => event.preventDefault();
    node.addEventListener("close", () => {
      const checked = [...$("#dialog-fields").querySelectorAll("input[type=checkbox]")].filter((x) => x.checked).map((x) => x.name);
      added.forEach((b) => b.remove()); defaults.forEach((b) => { b.hidden = false; });
      resolve(checks ? { action: result, checked } : result);
    }, { once: true });
    node.showModal();
    added[added.length - 1]?.focus();
  });
}
async function refreshVersionStatus() {
  try { state.versionStatus = await invoke("version_status"); } catch (error) { console.error("Không đọc được dữ liệu phiên bản:", error); }
}
async function updateVersions(kind) {
  const result = await runAutomation(() => invoke("update_versions", { kind }));
  state.versionStatus = { ...state.versionStatus, [kind]: result.status };
  reloadVersionTable(kind);
  toast(t("ver.updated", { kind: kindLabel(kind), count: result.status.count, files: result.files.length, folder: result.folder }));
}
// Cập nhật lần lượt các loại; lỗi một loại không chặn loại còn lại.
async function updateKinds(kinds) {
  const errors = [];
  for (const kind of kinds) {
    try { await updateVersions(kind); } catch (error) { errors.push(String(error)); }
  }
  if (errors.length) throw errors.join("\n");
}
async function updateAllVersions() {
  const kinds = configuredKinds();
  if (!kinds.length) throw t("ver.noScripts");
  await updateKinds(kinds);
}
// Tự động cập nhật (khi mở app / theo giờ hẹn) theo cấu hình đã lưu; mỗi mốc chỉ thử một lần.
async function autoUpdateTick(startup = false) {
  if (!state.ready || state.automationRunning || state.working || state.autoUpdating) return;
  const policy = savedAutomation().update || {};
  const now = localStamp(new Date());
  const today = now.slice(0, 10);
  let mark = "";
  if (policy.mode === "auto_startup" && startup) mark = `${today} 00:00`;
  else if (policy.mode === "auto_schedule") {
    const passed = (policy.times || []).map((x) => x.trim()).filter((x) => x <= now.slice(11, 16)).sort();
    if (passed.length) mark = `${today} ${passed[passed.length - 1]}`;
  }
  if (!mark || state.autoMark === mark) return;
  state.autoMark = mark;
  const kinds = configuredKinds().filter((kind) => (state.versionStatus?.[kind]?.fetched_at || "") < mark);
  if (!kinds.length) return;
  state.autoUpdating = true;
  try { await updateKinds(kinds); } catch (error) { toast(t("ver.autoFailed", { error }), true); } finally { state.autoUpdating = false; }
}
// Tải tài liệu mới và tạo version mới (sao chép version hiện hành) để người dùng cấu hình lại.
// Tạo version mới (sao chép version hiện hành) trỏ tới file vừa tải và đặt làm hiện hành.
function applyDownloaded(skuCode, number, revision, path, sheets) {
  const doc = state.settings.skus.find((s) => s.code === skuCode)?.documents.find((d) => d.number === number);
  if (!doc) return false;
  const base = doc.versions.find((v) => v.version === doc.active_version);
  const next = base ? structuredClone(base) : { check_version: false, version_sheet: "", version_cell: "", max_sublots: null, sheets: [], mappings: [], duplex: "" };
  let name = revision;
  for (let n = 2; doc.versions.some((v) => v.version === name); n++) name = `${revision} (${n})`;
  next.version = name; next.template = path;
  clearPageCounts(next);
  if (sheets) state.templateSheets[path] = sheets;
  doc.versions.push(next);
  doc.active_version = name;
  return true;
}
const downloadMode = () => savedAutomation().download_mode || "auto";
const downloadConfigured = () => Boolean(savedAutomation().download?.steps?.length);
// Tải bản mới của các tài liệu vào thư mục mọi SKU dùng chúng. Trả true nếu cấu hình đã
// được cập nhật (chế độ Tự động) và có thể kiểm tra lại để in tiếp.
async function downloadDocuments(documents) {
  if (state.dirty) throw t("ver.saveFirst");
  const plans = await invoke("plan_downloads", { documents });
  const errors = plans.filter((p) => p.error).map((p) => p.error);
  const usable = plans.filter((p) => !p.error);
  const dupes = usable.filter((p) => p.targets.some((x) => x.exists));
  let list = usable.map((p) => p.document);
  let overwrite = false;
  const reuse = [];
  if (dupes.length) {
    const files = dupes.map((p) => `${p.file_name} (${p.targets.filter((x) => x.exists).map((x) => x.folder).join(", ")})`).join("; ");
    const answer = await choice(t("dl.dupTitle"), t("dl.dupText", { files }), [["skip", t("dl.skip")], ["overwrite", t("dl.overwrite")]], false);
    if (answer === "overwrite") { overwrite = true; logEvent("version_download_overwrite", dupes.map((p) => p.file_name).join(", ")); }
    else {
      list = list.filter((d) => !dupes.some((p) => p.document === d));
      reuse.push(...dupes);
      logEvent("version_download_skipped", dupes.map((p) => p.file_name).join(", "));
    }
  }
  const results = list.length ? await runAutomation(() => invoke("download_documents", { documents: list, overwrite })) : [];
  errors.push(...results.filter((r) => r.error).map((r) => r.error));
  const ok = results.filter((r) => !r.error);
  const saved = ok.flatMap((r) => r.files.filter((f) => !f.skipped).map((f) => f.path));
  if (downloadMode() === "manual") {
    const message = [saved.length ? t("dl.savedManual", { files: saved.join("\n") }) : "", ...errors].filter(Boolean).join("\n");
    if (message) toast(message, Boolean(errors.length));
    return false;
  }
  let changed = 0;
  for (const r of ok) for (const f of r.files) if (applyDownloaded(f.sku, r.document, r.revision, f.path, f.sheets)) changed++;
  // Không tải lại file đã có: dùng luôn file <mã>_<revision>.xlsx sẵn trong thư mục.
  for (const p of reuse) for (const x of p.targets.filter((x) => x.exists)) if (applyDownloaded(x.sku, p.document, p.revision, `${x.folder}\\${p.file_name}`, null)) changed++;
  if (changed) await saveSettings();
  if (errors.length) { toast(errors.join("\n"), true); return false; }
  toast(t("dl.applied", { count: changed }));
  return changed > 0;
}
// Kiểm tra phiên bản trước khi xem trước/in; trả true nếu được phép tiếp tục.
// `accepted`: tài liệu người dùng đã xác nhận in bằng bản cũ trong lần kiểm tra này.
async function versionGate(staleOk = false, accepted = new Set()) {
  const result = await invoke("check_versions", { batches: state.batches, scope: scopeRequest() });
  if (!result.enabled) return true;
  if (result.stale && !staleOk) {
    const answer = await choice(t("ver.staleTitle"), result.fetched_at ? t("ver.staleText", { at: result.fetched_at }) : t("ver.noneText"), [["continue", t("ver.continue")], ["update", t("ver.updateNow")]]);
    if (answer === "update") {
      try { await updateAllVersions(); } catch (error) { toast(error, true); return false; }
      return versionGate(false, accepted);
    }
    if (answer !== "continue") return false;
    logEvent("version_stale_continue", result.fetched_at ? `${t("ver.staleTitle")} (${result.fetched_at})` : t("ver.noneText"));
  }
  const groups = [];
  for (const issue of result.newer.filter((i) => !accepted.has(i.document))) {
    let group = groups.find((g) => g.document === issue.document);
    if (!group) { group = { document: issue.document, name: issue.name, latest: issue.latest_version, state: issue.state, configured: new Set(), skus: new Set() }; groups.push(group); }
    group.configured.add(issue.configured); group.skus.add(issue.sku);
  }
  if (groups.length) {
    const describe = (g) => `${g.document}${g.name ? ` · ${g.name}` : ""}: ${[...g.configured].join(", ")} → ${g.latest} (${g.state}) · SKU ${[...g.skus].join(", ")}`;
    const canDownload = downloadConfigured();
    const answer = await choice(t("ver.newerTitle"), t(canDownload ? (downloadMode() === "manual" ? "ver.newerManual" : "ver.newerAuto") : "ver.newerNoScript"),
      canDownload ? [["old", t("ver.useOld")], ["download", t("ver.download")]] : [["old", t("ver.useOld")]], true,
      groups.map((g) => ({ name: g.document, label: describe(g), checked: canDownload })));
    if (answer.action === "cancel") { logEvent("version_cancelled", groups.map(describe).join(" | ")); return false; }
    const chosen = answer.action === "download" ? answer.checked : [];
    const old = groups.filter((g) => !chosen.includes(g.document));
    if (old.length) {
      const confirm = await choice(t("ver.confirmTitle"), t("ver.confirmText", { document: old.map((g) => g.document).join(", "), configured: [...new Set(old.flatMap((g) => [...g.configured]))].join(", ") }), [["use", t("ver.useAnyway")]]);
      if (confirm !== "use") { logEvent("version_cancelled", old.map(describe).join(" | ")); return false; }
      logEvent("version_old_confirmed", old.map(describe).join(" | "));
      old.forEach((g) => accepted.add(g.document));
    }
    if (chosen.length) {
      logEvent("version_update_chosen", chosen.join(", "));
      if (!await downloadDocuments(chosen)) return false;
      return versionGate(true, accepted);
    }
  }
  if (result.missing.length) {
    const answer = await choice(t("ver.missingTitle"), t("ver.missingText", { documents: result.missing.join(", ") }), [["continue", t("ver.continue")]]);
    if (answer !== "continue") return false;
    logEvent("version_missing_continue", result.missing.join(", "));
  }
  return true;
}

// Ghi quyết định của người dùng vào nhật ký (không chặn luồng nếu lỗi).
function logEvent(action, detail) {
  invoke("log_event", { action, detail }).catch((error) => console.error("Không ghi được nhật ký:", error));
}

// ------------------------------------------------------------- Bảng phiên bản
function reloadVersionTable(kind) {
  state.versionTables[kind] = null;
  if (state.page === "versions" && state.versionTab === kind) loadVersionTable(kind);
}
async function loadVersionTable(kind) {
  state.versionTables[kind] = "loading";
  try { state.versionTables[kind] = await invoke("version_table", { kind }); }
  catch (error) { state.versionTables[kind] = { error: String(error) }; }
  if (state.page === "versions" && state.versionTab === kind) render();
}
const statusPill = (status) => status === "update" ? `<span class="pill warn">${e(t("vt.update"))}</span>` : status === "missing" ? `<span class="pill muted">${e(t("vt.missing"))}</span>` : `<span class="pill">${e(t("vt.available"))}</span>`;
function versionTableHtml(kind) {
  const data = state.versionTables[kind];
  if (!Array.isArray(data)) return "";
  const filter = state.vfilter[kind];
  const words = filter.text.toLowerCase().split(/\s+/).filter(Boolean);
  const rows = data.filter((row) => {
    if (filter.status && row.status !== filter.status) return false;
    const text = [row.number, row.name, row.skus.join(" "), row.configured, row.version, row.state].join(" ").toLowerCase();
    return words.every((word) => text.includes(word));
  });
  const version = (row) => row.version ? e(row.version) : `<span class="muted">${e(t("vt.missing"))}</span>`;
  const body = kind === "sku"
    ? table([t("vt.sku"), t("vt.version"), t("vt.state")], rows.map((row) => `<tr><td class="code">${e(row.number)}</td><td class="code">${version(row)}</td><td>${e(row.state)}</td></tr>`), t("vt.none"))
    : table([t("vt.document"), t("vt.name"), "SKU", t("vt.configured"), t("vt.version"), t("vt.state"), t("vt.status")], rows.map((row) => `<tr class="${row.status === "update" ? "row-warn" : ""}"><td class="code nowrap">${e(row.number)}</td><td>${e(row.name)}</td><td>${e(row.skus.join(", "))}</td><td class="code">${e(row.configured || "—")}</td><td class="code">${version(row)}</td><td>${e(row.state)}</td><td>${statusPill(row.status)}</td></tr>`), t("vt.none"));
  return `<div class="table-scroll">${body}</div><p class="help">${e(t("vt.count", { shown: rows.length, total: data.length }))}</p>`;
}
function versionTablePage(kind) {
  const data = state.versionTables[kind];
  if (data === null) loadVersionTable(kind);
  const status = state.versionStatus?.[kind];
  const configured = configuredKinds().includes(kind);
  const busy = state.automationRunning ? "disabled" : "";
  const filter = state.vfilter[kind];
  const needUpdate = kind === "document" && Array.isArray(data) ? data.filter((row) => row.status === "update").length : 0;
  const statusFilter = kind === "document" ? `<label class="field">${e(t("vt.status"))}<select data-scope="vfilter" data-kind="${kind}" data-field="status">${selectOptions([["", t("vt.allStatus")], ["available", t("vt.available")], ["update", t("vt.update")], ["missing", t("vt.missing")]], filter.status)}</select></label>` : "";
  const content = data === null || data === "loading" ? `<p class="help">${e(t("log.loading"))}</p>` : data.error ? `<div class="banner error">${e(data.error)}</div>` : "";
  return `<div class="card"><div class="card-heading"><div><h2>${e(t(kind === "sku" ? "vt.skuTitle" : "vt.docTitle"))}</h2><p>${e(statusInfo(status))}</p></div>
      <div class="actions">${button(t("ver.updateKind", { kind: kindLabel(kind) }), "update-versions", "primary small", `data-kind="${kind}" ${configured && !busy ? "" : "disabled"}`)}${button(t("ver.import"), "import-versions", "secondary small", `data-kind="${kind}" ${busy}`)}${button(t("log.refresh"), "version-table-refresh", "secondary small", `data-kind="${kind}"`)}</div></div>
    ${state.dirty ? `<div class="banner">${e(t("vt.savedOnly"))}</div>` : ""}
    ${needUpdate ? `<div class="banner warn">${e(t("vt.needUpdate", { count: needUpdate }))}</div>` : ""}
    <div class="version-filters"><label class="field">${e(t("vt.search"))}<input type="search" data-scope="vfilter" data-kind="${kind}" data-field="text" value="${e(filter.text)}" placeholder="${e(t(kind === "sku" ? "vt.searchSku" : "vt.searchDoc"))}"></label>${statusFilter}</div>
    ${content}<div id="version-table">${versionTableHtml(kind)}</div></div>`;
}

function versionsPage() {
  const tab = (kind, label) => `<button class="${state.versionTab === kind ? "active" : ""}" data-action="vtab-${kind}">${e(label)}</button>`;
  return `${heading(t("versions.kicker"), t("page.versions"), t("versions.description"))}
    <div class="tabs">${tab("sku", t("versions.tabSku"))}${tab("document", t("versions.tabDoc"))}</div>
    ${versionTablePage(state.versionTab)}`;
}

// ------------------------------------------------------------- Nhật ký
const localStamp = (date) => date.toLocaleString("sv-SE").replace("T", " ");
function logRange() {
  const { preset, from, to } = state.log;
  if (preset) {
    const hours = { "24h": 24, "7d": 24 * 7, "30d": 24 * 30 }[preset];
    return { from: localStamp(new Date(Date.now() - hours * 3600 * 1000)), to: "" };
  }
  return { from: from ? `${from} 00:00:00` : "", to: to || from ? `${to || from} 23:59:59` : "" };
}
async function loadLog() {
  const range = logRange();
  state.log.loading = true; state.log.error = "";
  try { state.log.page = await invoke("query_log", { from: range.from, to: range.to, user: state.log.user }); }
  catch (error) { state.log.error = String(error); state.log.page = null; }
  finally { state.log.loading = false; if (state.page === "admin" && state.tab === "log") render(); }
}
const logActionLabel = (action) => {
  const key = `log.${action}`;
  const label = t(key);
  return label === key ? action : label;
};
function logPage() {
  const log = state.log;
  const preset = (value, label) => `<button type="button" class="button ${log.preset === value ? "primary" : "secondary"} small" data-action="log-preset" data-value="${value}">${e(label)}</button>`;
  const rows = (log.page?.entries || []).map((entry) => `<tr class="${entry.ok ? "" : "log-error"}"><td class="code nowrap">${e(entry.at)}</td><td>${e(entry.user.split("@")[0])}</td><td>${e(logActionLabel(entry.action))}</td><td class="log-detail">${e(entry.detail)}</td><td>${entry.ok ? `<span class="pill">${e(t("log.ok"))}</span>` : `<span class="pill danger">${e(t("log.failed"))}</span>`}</td></tr>`);
  const count = log.page ? t("log.count", { shown: log.page.entries.length, total: log.page.total }) : "";
  return `<div class="card"><div class="card-heading"><div><h2>${e(t("log.title"))}${infoButton("log.text")}</h2></div>${button(log.loading ? t("log.loading") : t("log.refresh"), "log-refresh", "secondary small", log.loading ? "disabled" : "")}</div>
    <div class="log-filters">
      <div class="actions">${preset("24h", t("log.last24h"))}${preset("7d", t("log.last7d"))}${preset("30d", t("log.last30d"))}</div>
      <label class="field">${e(t("log.from"))}<input type="date" data-scope="log" data-field="from" value="${e(log.from)}"></label>
      <label class="field">${e(t("log.to"))}<input type="date" data-scope="log" data-field="to" value="${e(log.to)}"></label>
      <label class="field">${e(t("log.user"))}<input data-scope="log" data-field="user" value="${e(log.user)}" placeholder="${e(t("log.userPlaceholder"))}"></label>
    </div>
    ${log.error ? `<div class="banner error">${e(log.error)}</div>` : ""}
    <div class="table-scroll">${table([t("log.at"), t("log.user"), t("log.action"), t("log.detail"), t("log.result")], rows, t("log.none"))}</div>
    <p class="help">${e(count)}</p></div>`;
}

// Danh sách template thiếu (không có trên máy cũ khi sao lưu): giữ đường dẫn cũ trong cấu hình.
function backupMissing(missing) {
  if (!missing?.length) return "";
  const shown = missing.slice(0, 8).map((path) => `<li class="code">${e(path)}</li>`).join("");
  const more = missing.length > 8 ? `<li>${e(t("backup.more", { count: missing.length - 8 }))}</li>` : "";
  return `<div class="banner">${e(t("backup.missing", { count: missing.length }))}<ul>${shown}${more}</ul></div>`;
}

function backupPage() {
  const b = state.backup;
  const busy = state.working ? "disabled" : "";
  const created = b.created ? `<div class="banner info">${e(t("backup.created", { skus: b.created.sku_count, templates: b.created.template_count }))}<div class="code">${e(b.created.path)}</div></div>${backupMissing(b.created.missing)}` : "";
  const info = b.info;
  const details = info ? `<div class="banner info">${e(t("backup.fileInfo", { date: info.created_at, version: info.app_version, skus: info.sku_count, templates: info.template_count }))}<div class="code">${e(info.path)}</div></div>
    ${info.root ? `<p class="help">${e(t("backup.oldRoot"))} <span class="code">${e(info.root)}</span></p>` : ""}
    ${backupMissing(info.missing)}
    <div class="field">${e(t("backup.dest"))}${infoButton("backup.destText")}
      <div class="actions">${button(t("backup.pickDest"), "backup-dest", "secondary small", busy)}<span class="code">${e(b.dest || t("backup.noDest"))}</span></div></div>
    <div class="actions">${button(state.working ? t("backup.restoring") : t("backup.restore"), "backup-restore", "primary", b.dest && !state.working ? "" : "disabled")}</div>` : "";
  const r = b.result;
  const result = r ? `<div class="banner info">${e(t("backup.restored", { written: r.templates.written, unchanged: r.templates.unchanged }))}${r.db_copy ? `<div>${e(t("backup.dbCopy"))} <span class="code">${e(r.db_copy)}</span></div>` : ""}</div>
    ${r.templates.conflicts.length ? `<div class="banner">${e(t("backup.conflictsDone", { count: r.templates.conflicts.length }))}</div>` : ""}
    ${backupMissing(r.missing)}` : "";
  return `${heading(t("backup.kicker"), t("page.backup"), t("backup.description"))}
    <div class="grid cols-2">
    <div class="card stack"><div class="card-heading"><div><h2>${e(t("backup.exportTitle"))}${infoButton("backup.exportText")}</h2></div></div>
      <p class="help">${e(t("backup.exportHelp"))}</p>
      <div class="actions">${button(t("backup.export"), "backup-export", "primary", busy)}</div>${created}</div>
    <div class="card stack"><div class="card-heading"><div><h2>${e(t("backup.restoreTitle"))}${infoButton("backup.restoreText")}</h2></div></div>
      <p class="help">${e(t("backup.restoreHelp"))}</p>
      <div class="actions">${button(t("backup.pick"), "backup-pick", "secondary", busy)}</div>${details}${result}</div>
  </div>`;
}

async function exportBackup() {
  if (state.dirty) throw t("backup.saveFirst");
  state.working = true; render();
  try {
    const info = await invoke("export_backup");
    if (info) { state.backup.created = info; toast(t("backup.createdToast")); }
  } finally { state.working = false; }
}

async function restoreBackup() {
  const b = state.backup;
  if (!b.info || !b.dest) return;
  const confirm = t("backup.confirm", { dest: b.dest }) + (state.dirty ? ` ${t("backup.confirmDirty")}` : "");
  if (await choice(t("backup.confirmTitle"), confirm, [["restore", t("backup.restore")]]) !== "restore") return;
  const conflicts = await invoke("backup_conflicts", { path: b.info.path, dest: b.dest });
  let overwrite = false;
  if (conflicts.length) {
    const list = conflicts.slice(0, 5).join("\n") + (conflicts.length > 5 ? `\n${t("backup.more", { count: conflicts.length - 5 })}` : "");
    const answer = await choice(t("backup.conflictTitle"), t("backup.conflictText", { count: conflicts.length, list }), [["keep", t("backup.keep")], ["overwrite", t("backup.overwrite")]]);
    if (answer === "cancel") return;
    overwrite = answer === "overwrite";
  }
  state.working = true; render();
  try {
    const result = await invoke("restore_backup", { path: b.info.path, dest: b.dest, overwrite });
    state.settings = result.saved.settings; state.persistedSettings = structuredClone(result.saved.settings); state.revision = result.saved.revision; state.dirty = false;
    state.versionTables = { sku: null, document: null }; state.autoMark = ""; state.templateSheets = {};
    state.sku = 0; resetDocSelection(); resetQueue();
    b.result = result;
    toast(t("backup.restoredToast"));
    await refreshVersionStatus();
  } finally { state.working = false; }
}

function overview() {
  const docs = state.settings.skus.reduce((sum, sku) => sum + sku.documents.length, 0);
  const pending = state.settings.skus.reduce((sum, sku) => sum + sku.documents.filter((doc) => !doc.active_version).length, 0);
  const step = (n) => `<div class="step"><div class="step-number">${e(t(`overview.step${n}`))}</div><h3>${e(t(`overview.step${n}Title`))}</h3><p>${e(t(`overview.step${n}Text`))}</p></div>`;
  return `${heading(t("overview.kicker"), t("page.overview"), t("overview.description"))}
    <div class="stack">
      <div class="card hero"><div class="eyebrow">DHR AUTO PRINT</div><h2>${e(t("overview.heroTitle"))}</h2><p>${e(t("overview.heroText"))}</p>${button(t("overview.start"), "go-input", "secondary")}</div>
      <div class="grid metrics">
        ${metric(t("overview.skus"), state.settings.skus.length, t("overview.skusDetail"), "◫")}
        ${metric(t("overview.docs"), docs, t("overview.docsDetail"), "▤")}
        ${metric(t("overview.batches"), state.batches.length, t("overview.batchesDetail"), "▦")}
        ${metric(t("overview.pending"), pending, t("overview.pendingDetail"), "◷")}
      </div>
      <div class="card"><div class="card-heading"><div><h2>${e(t("overview.stepsTitle"))}${infoButton("overview.stepsText")}</h2></div></div>
        <div class="steps">${step(1)}${step(2)}${step(3)}</div>
      </div>
      ${versionCard()}
      ${state.settings.skus.length === 0 ? `<div class="banner">${e(t("overview.noConfig"))}</div>` : ""}
    </div>`;
}

// Số trang khai báo của sheet không còn đúng khi đổi template hoặc thiết lập trang.
function clearPageCounts(version) { for (const sheet of version.sheets || []) sheet.page_count = null; }

// ------------------------------------------------------------- Phạm vi in
function batchScope(number) { return (state.scope[number] ||= { all: true, docs: {}, blank: false, set: "" }); }
function savedSku(code) { return state.persistedSettings.skus.find((s) => s.code === code); }
function docInScope(batch, number) { const s = batchScope(batch.number); return s.docs[number] ?? s.all; }
function scopeDocs(batch) { return (savedSku(batch.sku)?.documents || []).filter((d) => docInScope(batch, d.number)); }
// Phạm vi gửi backend; `dates` ({ "batch|mã": ngày }) là Issue Date gốc khi in lại.
function scopeRequest(dates = {}) {
  return state.batches.map((batch) => ({
    batch: batch.number, blank_mixing: batchScope(batch.number).blank && scopeUsesMixing(batch),
    documents: scopeDocs(batch).map((d) => ({ number: d.number, issue_date: dates[`${batch.number}|${d.number}`] || null })),
  }));
}
// SKU chưa cấu hình: vẫn cho kiểm tra để backend báo lỗi rõ ràng.
function scopeEmpty() { return state.batches.every((b) => savedSku(b.sku) && !scopeDocs(b).length); }
function setScopeDocs(batch, pick) {
  const s = batchScope(batch.number);
  s.docs = {};
  for (const d of savedSku(batch.sku)?.documents || []) s.docs[d.number] = pick(d.number);
}
function customUses(name, kind, stack = []) {
  const custom = customValue(name);
  if (!custom || stack.some((n) => sameName(n, custom.name))) return false;
  return tokensOf(custom.expression).some((token) => {
    const source = tokenSource(token);
    return source ? source[0] === kind : customUses(token, kind, [...stack, custom.name]);
  });
}
function scopeUsesMixing(batch) {
  return scopeDocs(batch).some((d) => d.versions.find((v) => v.version === d.active_version)?.mappings.some((m) => m.kind === "mixing_batch" || (m.kind === "custom" && customUses(m.argument, "mixing_batch"))));
}
function scopeCard() {
  if (!state.batches.length) return "";
  const busy = state.working ? "disabled" : "";
  const blocks = state.batches.map((batch, index) => {
    const sku = savedSku(batch.sku);
    const s = batchScope(batch.number);
    if (!sku) return `<div class="scope-batch"><div class="scope-head"><strong>${e(batch.number)}</strong><span class="pill warn">${e(t("scope.noSku", { sku: batch.sku }))}</span></div></div>`;
    const sets = sku.print_sets || [];
    const at = `data-index="${index}" ${busy}`;
    const docs = sku.documents.map((d) => `<label class="check"><input type="checkbox" data-scope="selection" data-field="scope-doc" data-index="${index}" data-doc="${e(d.number)}" ${docInScope(batch, d.number) ? "checked" : ""} ${busy}> <span><span class="code">${e(d.number)}</span><small>${e(d.name)}</small></span></label>`).join("");
    const missing = !String(batch.rows[0]?.["Mixing Lot"]?.text || "").trim();
    const mixing = scopeUsesMixing(batch) ? `<div class="scope-mixing ${missing && !s.blank ? "warn" : ""}"><label class="check"><input type="checkbox" data-scope="selection" data-field="scope-mixing" data-index="${index}" ${s.blank ? "" : "checked"} ${busy}> ${e(t("scope.requireMixing"))}</label>${infoButton("scope.requireMixingHelp")}${missing && !s.blank ? `<span>${e(t("scope.missingMixing"))}</span>` : ""}</div>` : "";
    return `<div class="scope-batch"><div class="scope-head"><div><strong>${e(batch.number)}</strong><small>${e(batch.sku)} · ${e(t("scope.subs", { count: batch.rows.length }))} · ${e(t("scope.selected", { selected: scopeDocs(batch).length, total: sku.documents.length }))}</small></div>
        <div class="actions"><select data-scope="selection" data-field="scope-set" data-index="${index}" aria-label="${e(t("scope.set"))}" ${busy}>${selectOptions(sets.map((x) => [x.name, x.name]), s.set, t(sets.length ? "scope.chooseSet" : "scope.noSets"))}</select>
        ${button(t("scope.saveSet"), "scope-save-set", "secondary small", at)}${s.set ? button(t("scope.deleteSet"), "scope-delete-set", "danger small", at) : ""}
        ${button(t("queue.selectAll"), "scope-all", "secondary small", at)}${button(t("queue.selectNone"), "scope-none", "secondary small", at)}</div></div>
      <div class="scope-docs">${docs}</div>${mixing}</div>`;
  }).join("");
  return `<div class="card"><div class="card-heading"><div><h2>${e(t("scope.title"))}${infoButton("scope.help")}</h2></div></div>${blocks}${scopeEmpty() ? `<div class="banner">${e(t("scope.empty"))}</div>` : ""}</div>`;
}
function scopeChanged() { resetQueue(); }
async function runPreview(scope, reason) {
  state.working = true; render();
  try {
    state.preview = await invoke("preview_plan", { batches: state.batches, target: targetValue(), scope, reason });
    state.printSelection = state.preview.plan.jobs.map(() => true);
    state.pdfExported = false;
    state.printResult = null; toast(t(state.preview.blocked.length ? "queue.checkedBlocked" : "queue.checked"), state.preview.blocked.length > 0);
  } finally { state.working = false; render(); }
}

// ------------------------------------------------------------- Lịch sử in
async function loadHistory() {
  const h = state.history;
  h.loading = true; h.error = ""; render();
  try { h.runs = await invoke("print_history", { text: h.text }); }
  catch (error) { h.runs = []; h.error = String(error); }
  finally { h.loading = false; if (state.page === "input") render(); }
}
function historyCard() {
  const h = state.history;
  const rows = (h.runs || []).map((run, index) => {
    const batches = run.batches.map((b) => `<strong>${e(b.number)}</strong><small>${e(b.sku)} · ${e(run.jobs.filter((j) => j.batch === b.number).map((j) => j.document).join(", "))}</small>`).join("");
    return `<tr class="${run.ok ? "" : "log-error"}"><td class="code nowrap">${e(run.at)}</td><td>${e(run.user.split("@")[0])}</td><td>${batches}</td><td>${e(run.reason || "—")}</td><td>${button(t("history.reprint"), "history-reprint", "secondary small", `data-index="${index}"`)}</td></tr>`;
  });
  const list = h.runs === null ? "" : table([t("log.at"), t("log.user"), "Batch", t("history.reason"), ""], rows, t("history.none"));
  return `<div class="card"><div class="card-heading"><div><h2>${e(t("history.title"))}${infoButton("history.help")}</h2></div></div>
    <div class="history-search"><input type="search" data-scope="history" value="${e(h.text)}" placeholder="${e(t("history.placeholder"))}" aria-label="${e(t("history.placeholder"))}">${button(t(h.loading ? "log.loading" : "history.search"), "history-search", "secondary", h.loading ? "disabled" : "")}</div>
    ${h.error ? `<div class="banner error">${e(h.error)}</div>` : ""}${list}</div>`;
}

function inputPage() {
  const rows = state.batches.map((batch) => `<tr><td><strong>${e(batch.number)}</strong></td><td>${e(batch.sku)}</td><td>${batch.rows.length}</td><td>${e(batch.rows[0]?.["Planned Date"]?.text || "—")}</td><td><span class="pill">${e(t("input.imported"))}</span></td></tr>`);
  return `${heading(t("input.kicker"), t("page.input"), t("input.description"), button(t("input.next"), "go-queue", "primary", state.batches.length ? "" : "disabled"))}
    <div class="stack">
      <div class="grid cols-2">
        <div class="card"><div class="card-heading"><div><h2>${e(t("input.fileTitle"))}${infoButton(["input.fileText", "input.fileHelp"])}</h2></div><span class="metric-icon">⇩</span></div><div class="actions">${button(t("input.chooseFile"), "import-file", "primary")}</div></div>
        <div class="card"><div class="card-heading"><div><h2>${e(t("input.pasteTitle"))}${infoButton("input.pasteText")}</h2></div><span class="metric-icon">▦</span></div><textarea id="paste-input" rows="4" placeholder="${e(t("input.pastePlaceholder"))}">${e(state.paste)}</textarea><div class="actions">${button(t("input.readPaste"), "import-paste")}</div></div>
      </div>
      <div class="card"><div class="card-heading"><div><h2>${e(t("input.batchesTitle"))}${infoButton("input.batchesText")}</h2></div><span id="batch-count" class="pill muted">${e(t("input.batchCount", { count: state.batches.length }))}</span></div>
        <div id="batch-list">${table(["Batch Number", "SKU", "Sub-batch", "Planned Date", t("input.status")], rows, t("input.noData"))}</div>
      </div>
      ${historyCard()}
    </div>`;
}

// Tài liệu được chọn in trong bản xem trước (mặc định chọn tất cả).
const blockedJob = (index) => state.preview?.blocked?.find((b) => b.job === index);
function isJobSelected(index) { return !blockedJob(index) && state.printSelection?.[index] !== false; }
function selectedJobs() { return (state.preview?.plan.jobs || []).map((_, i) => i).filter(isJobSelected); }
function queuePage() {
  const jobs = state.preview?.plan.jobs || [];
  const pageCounts = state.preview?.pages || [];
  const sheetPages = (job, sheet) => pageCounts.find((p) => p.batch === job.batch && p.document === job.document && p.sheet === sheet)?.count;
  const sheetCell = (job) => {
    const counts = job.sheets.map((sheet) => sheetPages(job, sheet));
    if (counts.some((n) => !(n > 0))) return e(job.sheets.join(", "));
    const total = counts.reduce((sum, n) => sum + n, 0);
    return `${e(job.sheets.map((sheet, i) => `${sheet} (${counts[i]})`).join(", "))}<small>${e(t("queue.totalPages", { count: total }))}</small>`;
  };
  const jobRows = jobs.map((job, index) => `<tr><td><input type="checkbox" data-scope="selection" data-field="print-job" data-index="${index}" ${isJobSelected(index) ? "checked" : ""} aria-label="${e(t("queue.selectJob", { document: job.document }))}" ${state.working || blockedJob(index) ? "disabled" : ""}></td><td><strong>${e(job.batch)}</strong><small>${e(job.sku)}</small></td><td><strong class="code">${e(job.document)}</strong><small>${e(job.name)}</small></td><td>${e(job.version)}</td><td>${sheetCell(job)}</td><td>${blockedJob(index) ? `<span class="pill danger">${e(t("queue.blockedPill"))}</span>` : `<span class="pill">${e(t("queue.checkedPill"))}</span>`}</td></tr>`);
  const details = jobs.map((job) => `<details class="job-detail"><summary><strong>${e(job.document)}</strong><span>${e(job.batch)} · ${e(job.name)}</span><span class="detail-arrow">${e(t("queue.viewData"))}</span></summary>${(job.pages || []).map((p) => `<p class="help">${e(t("page.queueLine", { sheet: p.sheet, summary: pageSummary(p.setup) }))}</p>`).join("")}${table(["Worksheet", t("queue.cell"), t("queue.value"), t("queue.type")], (job.writes || []).map((w) => `<tr><td>${e(w.sheet)}</td><td class="code">${e(w.cell)}</td><td>${e(w.kind === "clear" ? t("queue.blank") : w.value)}</td><td>${e(w.kind)}</td></tr>`), t("queue.noCells"))}</details>`).join("");
  let result = "";
  if (state.printResult?.pdf) {
    const r = state.printResult;
    result = `<div class="banner ${r.ok ? "info" : "error"}"><strong>${e(r.ok ? t("queue.pdfOk", { count: r.sent.length }) : t("queue.pdfFailed"))}</strong><br>${e(t("queue.folder"))} <span class="code">${e(r.folder)}</span>${r.error ? `<br>${e(r.error)}` : ""}${r.current && !r.ok ? `<br>${e(t("queue.processing"))} ${e(r.current)}` : ""}${r.sent.length ? `<br>${r.sent.map((file) => e(file)).join("<br>")}` : ""}</div>${resultWarnings(r)}`;
  } else if (state.printResult) {
    const r = state.printResult;
    result = `<div class="banner ${r.ok ? "info" : "error"}"><strong>${e(r.ok ? t("queue.printOk") : t("queue.printFailed"))}</strong><br>${e(r.error || t("queue.printNote"))}${r.current ? `<br>${e(t("queue.processing"))} ${e(r.current)}` : ""}<br>${e(t("queue.sent"))} ${r.sent.length ? e(r.sent.join("; ")) : e(t("queue.noneSent"))}${!r.ok && r.phase === "print" ? `<br>${e(t("queue.checkQueue"))}` : ""}</div>${resultWarnings(r)}`;
  }
  const preview = state.preview;
  const previewBody = preview ? `<div id="preview-result">
      <div class="banner info">${preview.target.kind === "pdf" ? t("queue.targetPdf") : t("queue.targetPrinter", { name: e(preview.printer) })}</div>
      ${preview.printer_warning ? `<div class="banner">${e(preview.printer_warning)}</div>` : ""}${(preview.blocked || []).map((b) => `<div class="banner error">${e(b.reason)}</div>`).join("")}${[...(preview.plan.warnings || []), ...(preview.page_warnings || [])].map((warning) => `<div class="banner">${e(warning)}</div>`).join("")}
      <div class="section-title"><h3>${e(t("queue.checkedCount", { count: jobs.length }))}</h3><span class="pill">${e(t("queue.checkedByExcel"))}</span></div>
      <div class="section-title"><p class="help">${e(t("queue.selectedCount", { selected: selectedJobs().length, total: jobs.length }))}</p><div class="actions">${button(t("queue.selectAll"), "select-all-jobs", "secondary small", state.working ? "disabled" : "")}${button(t("queue.selectNone"), "select-no-jobs", "secondary small", state.working ? "disabled" : "")}</div></div>
      ${table(["✓", "Batch", t("queue.document"), "Version", "Worksheet", t("input.status")], jobRows, t("queue.noDocuments"))}
      <div class="section-title"><h3>${e(t("queue.detailTitle"))}${infoButton("queue.detailText")}</h3></div>${details}
      <div class="section-title">${preview.target.kind === "pdf"
        ? `<span class="spacer"></span><label class="check"><input type="checkbox" data-scope="selection" data-field="pdf-merge" ${state.pdfMerge ? "checked" : ""} ${state.working ? "disabled" : ""}> ${e(t("queue.pdfMerge"))}</label>${infoButton(state.pdfMerge ? "queue.pdfMergeHelp" : "queue.pdfHelp")}${button(t("queue.exportPdf"), "export-pdf", "primary", state.working || !selectedJobs().length ? "disabled" : "")}`
        : `<span class="spacer"></span>${infoButton("queue.printHelp")}${button(t("queue.print"), "print", "primary", state.working || !preview.printer_supported || !selectedJobs().length ? "disabled" : "")}`}</div>${selectedJobs().length ? "" : `<div class="banner">${e(t("queue.noneSelected"))}</div>`}${preview.target.kind === "pdf" && state.pdfExported ? printAfterPdf() : ""}</div>`
    : empty(t("queue.noPreview"), t("queue.noPreviewText"), "◷");
  return `${heading(t("queue.kicker"), t("page.queue"), t("queue.description"))}
    <div class="stack">
      ${!state.batches.length ? `<div class="banner">${e(t("queue.noData"))}</div>` : ""}
      ${state.dirty ? `<div class="banner">${e(t("queue.dirty"))}</div>` : ""}
      ${result}
      ${targetCard()}
      ${scopeCard()}
      <div class="card"><div class="card-heading"><div><h2>${e(t("queue.checkTitle"))}${infoButton("queue.checkText")}</h2></div>${button(state.working ? t("queue.checking") : t("queue.check"), "preview", "primary", !state.batches.length || state.dirty || state.working || scopeEmpty() ? "disabled" : "")}</div>
        ${previewBody}
      </div>
    </div>`;
}

// Sau khi xuất PDF thành công: in ngay bản xem trước này ra máy in thật, không cần kiểm tra lại.
function printAfterPdf() {
  const options = printerOptions();
  if (!options.some(([value]) => value === state.pdfPrinter)) options.splice(1, 0, [state.pdfPrinter, t("queue.notFound", { name: state.pdfPrinter.slice("printer:".length) })]);
  const virtual = pdfPrinterVirtual();
  const disabled = state.working || virtual || !selectedJobs().length || state.printers === "loading";
  return `<div class="section-title"><h3>${e(t("queue.printAfterPdfTitle"))}${infoButton("queue.printAfterPdfHelp")}</h3></div>
    <div class="section-title"><label class="field">${e(t("queue.pdfPrinter"))}<select data-scope="selection" data-field="pdf-printer" ${state.working ? "disabled" : ""}>${selectOptions(options, state.pdfPrinter)}</select></label><span class="spacer"></span>${button(t("queue.printAfterPdf"), "print-after-pdf", "primary", disabled ? "disabled" : "")}</div>
    ${virtual ? `<div class="banner">${e(t("queue.pdfPrinterVirtual"))}</div>` : ""}`;
}

// Mục SKU khớp ô tìm kiếm (theo mã hoặc family).
function skuMatches(sku) {
  const words = String(state.skuFilter || "").toLowerCase().split(/\s+/).filter(Boolean);
  const text = `${sku.code} ${sku.family}`.toLowerCase();
  return words.every((word) => text.includes(word));
}
function skuItems() {
  const items = state.settings.skus.map((sku, index) => [sku, index]).filter(([sku]) => skuMatches(sku)).map(([sku, index]) => `<button type="button" data-action="select-sku" data-index="${index}" class="${index === state.sku ? "active" : ""}"><strong>${e(sku.code)}</strong><small>${e(sku.family || t("sku.noFamily"))} · ${e(t("sku.docCount", { count: sku.documents.length }))}</small></button>`).join("");
  return items || `<p class="help">${e(t(state.settings.skus.length ? "sku.noMatch" : "sku.none"))}</p>`;
}
function skuList() {
  return `<div class="card"><div class="card-heading"><div><h2>${e(t("sku.listTitle"))}</h2><p>${e(t("sku.count", { count: state.settings.skus.length }))}</p></div>${button("+", "add-sku", "secondary small", `title="${e(t("sku.add"))}"`)}</div>
    <input type="search" class="list-search" data-scope="skufilter" value="${e(state.skuFilter || "")}" placeholder="${e(t("sku.search"))}" aria-label="${e(t("sku.search"))}">
    <div id="sku-items" class="item-list scroll-list" data-fit>${skuItems()}</div></div>`;
}
// Danh sách tài liệu của SKU đang chọn (cột trái, ngay dưới danh sách SKU).
function docList() {
  const sku = selectedSku();
  if (!sku) return "";
  const items = sku.documents.map((doc, index) => {
    const active = index === state.doc;
    const version = doc.active_version ? `<span class="pill">${e(doc.active_version)}</span>` : `<span class="pill warn">${e(t("sku.notChosen"))}</span>`;
    const pick = active
      ? `<span class="icon-button selected" title="${e(t("sku.selected"))}" aria-label="${e(t("sku.selected"))}">✓</span>`
      : `<button type="button" class="icon-button" data-action="select-doc" data-index="${index}" title="${e(t("sku.configure"))}" aria-label="${e(t("sku.configure"))}">⚙</button>`;
    return `<div class="list-item ${active ? "active" : ""}"><button type="button" class="list-main" data-action="select-doc" data-index="${index}"><strong class="code">${e(doc.number)}</strong><small>${e(doc.name || "—")}</small><small>${version} · ${e(t("sku.versionCount", { count: doc.versions.length }))}</small></button>
      <div class="list-tools">${moveButtons("doc-up", "doc-down", index, sku.documents.length)}${pick}</div></div>`;
  }).join("");
  return `<div class="card"><div class="card-heading"><div><h2>${e(t("sku.docsTitle"))}</h2><p>${e(t("sku.docCount", { count: sku.documents.length }))}</p></div>${button("+", "add-doc", "secondary small", `title="${e(t("sku.addDoc"))}"`)}</div>
    <div class="item-list scroll-list" data-fit>${items || `<p class="help">${e(t("sku.noDocs"))}</p>`}</div></div>`;
}

function mappingRow(m, index, sheets, count) {
  const placeholder = m.kind === "formula" ? "=…" : m.kind === "text" ? t("map.placeholderText") : m.kind === "number" ? t("map.placeholderNumber") : "—";
  const argAttrs = `data-scope="mapping" data-index="${index}" data-field="argument" aria-label="${e(t("map.value"))}"`;
  let argument;
  if (m.kind === "custom") {
    const names = state.settings.custom_values.map((c) => c.name);
    const missing = m.argument && !customValue(m.argument);
    argument = `<select ${argAttrs} class="${missing ? "invalid" : ""}"><option value="">${e(names.length ? t("map.chooseCustom") : t("map.noCustom"))}</option>${missing ? `<option value="${e(m.argument)}" selected>${e(t("sheet.missing", { name: m.argument }))}</option>` : ""}${names.map((name) => `<option value="${e(name)}" ${sameName(name, m.argument) ? "selected" : ""}>${e(name)}</option>`).join("")}</select>`;
  } else if (isSolutionKind(m.kind)) {
    const names = solutionNames();
    const missing = m.argument && !hasSolution(m.argument);
    argument = `<select ${argAttrs} class="${missing || !m.argument ? "invalid" : ""}"><option value="">${e(names.length ? t("map.chooseSolution") : t("map.noSolution"))}</option>${missing ? `<option value="${e(m.argument)}" selected>${e(t("sheet.missing", { name: m.argument }))}</option>` : ""}${names.map((name) => `<option value="${e(name)}" ${sameName(name, m.argument) ? "selected" : ""}>${e(name)}</option>`).join("")}</select>`;
  } else {
    argument = `<input ${argAttrs} value="${e(m.argument)}" placeholder="${e(placeholder)}" ${hasValue(m.kind) ? "" : "disabled"}>`;
  }
  return `<tr>
    <td>${sheetControl(sheets, `data-scope="mapping" data-index="${index}" data-field="sheet"`, m.sheet, "Worksheet")}</td>
    <td><input class="cell-range" data-scope="mapping" data-index="${index}" data-field="cell" value="${e(m.cell)}" placeholder="A1 / A1:D3" aria-label="${e(t("map.cell"))}"></td>
    <td><select data-scope="mapping" data-index="${index}" data-field="kind" aria-label="${e(t("map.source"))}">${selectOptions(sourceKinds, m.kind)}</select></td>
    <td>${argument}</td>
    <td><input class="short" type="number" min="1" data-scope="mapping" data-index="${index}" data-field="sublot_index" value="${m.sublot_index === null ? "" : m.sublot_index + 1}" placeholder="—" aria-label="${e(t("map.sublotOrder"))}" ${needsSublot(m) ? "" : "disabled"}></td>
    <td>${button(formatSummary(m.format), "edit-format", `${m.format ? "primary" : "secondary"} small`, `data-index="${index}" title="${e(t("fmt.edit"))}"`)}</td>
    <td><div class="step-actions">${moveButtons("map-up", "map-down", index, count)}${button(t("common.delete"), "remove-mapping", "danger small", `data-index="${index}"`)}</div></td></tr>`;
}
// Tóm tắt định dạng ô ánh xạ (vd "Arial 10 · B · center").
function formatSummary(format) {
  if (!format) return t("fmt.template");
  const parts = [[format.font_name, format.font_size].filter((x) => x !== null && x !== "").join(" ")];
  const flags = [format.bold && "B", format.italic && "I", format.underline && "U"].filter(Boolean).join("");
  if (flags) parts.push(flags);
  if (format.h_align) parts.push(t(`fmt.align_${format.h_align}`));
  const text = parts.filter(Boolean).join(" · ");
  return text || t("fmt.custom");
}
const triState = (value) => value === true ? "true" : value === false ? "false" : "";
const fromTriState = (value) => value === "true" ? true : value === "false" ? false : null;
function formatFields(format) {
  const f = format || {};
  const tri = (name, label) => ({ name, label, options: [["", t("fmt.keep")], ["true", t("common.yes")], ["false", t("common.no")]], value: triState(f[name]) });
  return [
    { name: "font_name", label: t("fmt.font"), value: f.font_name || "", placeholder: "Arial", required: false },
    { name: "font_size", label: t("fmt.size"), value: f.font_size ?? "", placeholder: "10", required: false },
    tri("bold", t("fmt.bold")), tri("italic", t("fmt.italic")), tri("underline", t("fmt.underline")),
    { name: "color", label: t("fmt.color"), value: f.color || "", placeholder: "#000000", required: false },
    { name: "number_format", label: t("fmt.numberFormat"), value: f.number_format || "", placeholder: "General / 0.00 / @", required: false },
    { name: "h_align", label: t("fmt.hAlign"), options: [["", t("fmt.keep")], ["left", t("fmt.align_left")], ["center", t("fmt.align_center")], ["right", t("fmt.align_right")], ["justify", t("fmt.align_justify")]], value: f.h_align || "" },
    { name: "v_align", label: t("fmt.vAlign"), options: [["", t("fmt.keep")], ["top", t("fmt.align_top")], ["center", t("fmt.align_center")], ["bottom", t("fmt.align_bottom")]], value: f.v_align || "" },
    tri("wrap", t("fmt.wrap")),
    { type: "checkbox", name: "reset", checked: false, label: t("fmt.reset") },
  ];
}
function parseFormat(data) {
  const size = String(data.font_size || "").trim().replace(",", ".");
  const format = {
    font_name: String(data.font_name || "").trim(), font_size: size === "" ? null : Number(size),
    bold: fromTriState(data.bold), italic: fromTriState(data.italic), underline: fromTriState(data.underline),
    color: String(data.color || "").trim().toUpperCase(), number_format: String(data.number_format || ""),
    h_align: data.h_align || "", v_align: data.v_align || "", wrap: fromTriState(data.wrap),
  };
  if (format.font_size !== null && !(format.font_size >= 1 && format.font_size <= 409)) throw t("fmt.badSize");
  if (format.color && !/^#[0-9A-F]{6}$/.test(format.color)) throw t("fmt.badColor");
  const empty = !format.font_name && format.font_size === null && !format.color && !format.number_format && !format.h_align && !format.v_align && [format.bold, format.italic, format.underline, format.wrap].every((x) => x === null);
  return empty ? null : format;
}

// Ô thông số đóng gói của SKU (nguồn Alu Label / Carton Label); trống = null.
function packingField(label, key, step, placeholder) {
  const value = selectedSku()?.packing?.[key] ?? "";
  return `<label class="field">${e(t(label))}<input type="number" min="0" step="${step}" data-scope="packing" data-field="${key}" value="${e(value)}" placeholder="${e(placeholder)}"></label>`;
}
function skuDetails() {
  const sku = selectedSku();
  if (!sku) return `<div class="card">${empty(t("sku.noneSelected"), t("sku.noneSelectedText"), "◫")}</div>`;
  const doc = selectedDoc();
  const v = selectedVersion();
  const savedDocument = state.persistedSettings.skus.find((item) => item.code === sku.code)?.documents.find((item) => item.number === doc?.number);
  const versionLocked = Boolean(v?.version && savedDocument?.versions.some((item) => item.version === v.version));
  const versionOptions = doc ? doc.versions.map((item, index) => [String(index), item.version || t("doc.noVersionName")]) : [];
  if (v?.template) loadTemplateSheets(v.template);
  const sheets = templateSheets(v);
  const sheetRows = v?.sheets.map((sheet, index) => `<tr><td>${sheetControl(sheets, `data-scope="sheet" data-index="${index}" data-field="name"`, sheet.name, t("sheets.name"))}</td><td><input class="short" data-scope="sheet" data-index="${index}" data-field="sublots" value="${e(sublotText(sheet))}" placeholder="—" aria-label="${e(t("sheets.sublot"))}"></td><td><input class="short" type="number" min="1" data-scope="sheet" data-index="${index}" data-field="page_count" value="${sheet.page_count ?? ""}" placeholder="—" aria-label="${e(t("sheets.pages"))}"></td><td>${button(t("page.edit"), "page-setup", "secondary small", `data-index="${index}" ${sheet.name ? "" : "disabled"}`)}</td><td>${button(t("common.delete"), "remove-sheet", "danger small", `data-index="${index}"`)}</td></tr>`) || [];
  const mapRows = v?.mappings.map((m, index) => mappingRow(m, index, sheets, v.mappings.length)) || [];
  const canCopy = v && v.mappings.some((m) => m.sheet) && v.sheets.filter((s) => s.name).length >= 2;
  const skuCard = `<div class="card"><div class="card-heading"><div><h2>${e(sku.code)}${infoButton("sku.detailText")}</h2></div><div class="actions">${button(t("sku.relink"), "relink-templates", "secondary small", sku.documents.some((d) => d.versions.some((x) => x.template)) ? "" : "disabled")}${button(t("sku.clone"), "clone-sku", "secondary small")}${button(t("sku.delete"), "delete-sku", "danger small")}</div></div>
    <div class="form-grid two">${field(t("sku.code"), "sku", "code", sku.code)}${field("Family", "sku", "family", sku.family, { options: state.settings.families.map((f) => [f.name, f.name]), placeholder: t("sku.chooseFamily") })}</div>
    <div class="section-title"><h3>${e(t("pack.title"))}${infoButton(["pack.help", "pack.helpBuffer"])}</h3></div>
    <div class="form-grid four">${packingField("pack.kitsPerBag", "kits_per_bag", "1", "—")}${packingField("pack.bagsPerCarton", "bags_per_carton", "1", "—")}${packingField("pack.aluBuffer", "alu_buffer", "any", "1")}${packingField("pack.cartonBuffer", "carton_buffer", "any", "1")}</div></div>`;
  if (!doc) return `<div class="stack">${skuCard}<div class="card">${empty(t("sku.noDocs"), t("sku.noDocsText"), "▤")}</div></div>`;
  const templateInfo = v ? `<div class="wide help"><div class="code">${e(v.template || t("version.noTemplate"))}</div>${v.template ? `<div class="template-sheets"><span>${e(templateStatus(v))}</span>${button(t("version.reloadSheets"), "reload-sheets", "secondary small")}<label class="check"><input type="checkbox" data-scope="selection" data-field="skip-revision-history" ${state.skipRevisionHistory ? "checked" : ""}> ${e(t("version.skipRevision"))}</label></div>` : ""}</div>
    ${v.template && !templateMatches(v.template, doc.number) ? `<div class="wide banner">${e(t("version.templateMismatch", { number: doc.number }))}</div>` : ""}` : "";
  const versionBlock = doc.versions.length ? `<div class="form-grid four"><label class="field">${e(t("doc.editing"))}<select data-scope="selection" data-field="version">${selectOptions(versionOptions, String(state.version))}</select></label>
      ${field(t("sku.activeVersion"), "doc", "active_version", doc.active_version, { options: doc.versions.filter((x) => x.version).map((x) => [x.version, x.version]), placeholder: t("sku.notChosen") })}
      ${v ? field(t("version.name"), "version", "version", v.version, { placeholder: t("version.namePlaceholder"), readonly: versionLocked }) : ""}
      ${v ? field(t("version.sublots"), "version", "max_sublots", v.max_sublots ?? "", { type: "number", min: 1, placeholder: t("version.sublotsPlaceholder") }) : ""}</div>` : `<div class="banner">${e(t("doc.noVersions"))}</div>`;
  const checkBlock = v ? `<div class="version-row"><label class="check"><input type="checkbox" data-scope="version" data-field="check_version" ${v.check_version ? "checked" : ""}> <span>${e(t("version.checkVersion"))}${infoButton("version.checkVersionHelp")}</span></label>
      <label class="field check-sheet">${e(t("version.checkSheet"))}${sheetControl(sheets, 'data-scope="version" data-field="version_sheet"', v.version_sheet, t("version.checkSheet"))}</label>
      <label class="field fit">${e(t("version.checkCell"))}<input class="cell-input" data-scope="version" data-field="version_cell" value="${e(v.version_cell)}" placeholder="${e(t("version.checkCellPlaceholder"))}"></label>
      <label class="field fit"><span>${e(t("version.duplex"))}${infoButton("version.duplexHelp")}</span><select data-scope="version" data-field="duplex">${selectOptions([["", t("version.duplexTemplate")], ["simplex", t("version.duplexSimplex")], ["long", t("version.duplexLong")], ["short", t("version.duplexShort")]], v.duplex || "")}</select></label></div>` : "";
  return `<div class="stack">${skuCard}
    <div class="card"><div class="card-heading"><div><h2>${e(t("doc.title", { number: doc.number }))}${infoButton("doc.text")}</h2></div><div class="actions">${button(t("doc.clone"), "clone-doc", "secondary small")}${button(t("doc.delete"), "delete-doc", "danger small")}</div></div>
      <div class="form-grid three">${field("Document number", "doc", "number", doc.number)}${field(t("doc.name"), "doc", "name", doc.name)}
        <label class="field">${e(t("version.template"))}<button type="button" class="button secondary" data-action="pick-template" ${v ? "" : "disabled"}>${e(t("version.pickTemplate"))}</button></label>
        ${templateInfo}</div>
      <div class="section-title"><h3>${e(t("doc.versionsTitle"))}${infoButton("doc.versionsHelp")}</h3><div class="actions">${v && v.version && v.version !== doc.active_version ? button(t("doc.deleteVersion"), "delete-version", "danger small") : ""}${button(t("doc.addVersion"), "add-version", "secondary small")}</div></div>
      ${versionBlock}
      ${v ? `${checkBlock}
      <div class="section-title"><h3>${e(t("sheets.title"))}${infoButton([sheets ? "sheets.helpPick" : "sheets.helpNoTemplate", "sheets.help", "sheets.pagesHelp"])}</h3><div class="actions">${button(t("sheets.readPages"), "read-page-counts", "secondary small", v.template && v.sheets.some((x) => x.name) ? "" : "disabled")}${button(t("page.read"), "read-page-setup", "secondary small", v.sheets.some((x) => x.name) ? "" : "disabled")}${sheets ? button(t("sheets.addAll"), "add-all-sheets", "secondary small") : ""}</div></div>
      ${table([t("sheets.name"), t("sheets.sublot"), t("sheets.pages"), t("page.column"), ""], sheetRows, t("sheets.none"))}
      <div class="table-footer-actions">${button(t("sheets.add"), "add-sheet", "secondary small")}</div>
      <div class="section-title"><h3>${e(t("map.title"))}${infoButton(["map.help", "map.footer"])}</h3><div class="actions">${button(t("map.copy"), "copy-mappings", "secondary small", canCopy ? "" : "disabled")}</div></div>
      ${table(["Worksheet", t("map.cell"), t("map.source"), t("map.value"), t("map.sublot"), t("fmt.column"), ""], mapRows, t("map.none"))}
      <div class="table-footer-actions">${button(t("map.add"), "add-mapping", "secondary small")}</div>` : ""}
    </div></div>`;
}

const dateFormats = ["yyyy/mm/dd", "dd/mm/yyyy", "mm/dd/yyyy", "yyyy-mm-dd", "dd-mmm-yyyy", "dd mmm yyyy", "dd.mm.yyyy", "mmm yyyy", "mm/yyyy", "yyyymmdd"];
// Ô định dạng ngày tự do kèm xem trước ngày hôm nay (backend kiểm tra và hiển thị).
function dateFormatField(label, key, value, placeholder) {
  updateDatePreview(value);
  return `<label class="field"><span>${e(t(label))}${infoButton("family.formatHelp")}</span><input list="date-formats" data-scope="family" data-field="${key}" value="${e(value)}" placeholder="${e(placeholder)}"><small class="date-preview ${state.datePreview[value]?.error ? "error" : ""}" data-format-of="${key}">${e(datePreviewText(value))}</small></label>`;
}
function datePreviewText(format) {
  const p = state.datePreview[format];
  return !format || !p ? "" : p.error ? p.error : t("family.today", { date: p.text });
}
function updateDatePreview(format) {
  if (!format || state.datePreview[format] || !invoke) return;
  state.datePreview[format] = { text: "…" };
  invoke("preview_date_format", { format }).then((text) => { state.datePreview[format] = { text }; }, (error) => { state.datePreview[format] = { error: String(error) }; }).finally(showDatePreviews);
}
function showDatePreviews() {
  document.querySelectorAll("[data-format-of]").forEach((node) => { const format = selectedFamily()?.[node.dataset.formatOf] || ""; node.textContent = datePreviewText(format); node.classList.toggle("error", Boolean(state.datePreview[format]?.error)); });
}
function familyPage() {
  const family = selectedFamily();
  const items = state.settings.families.map((item, index) => `<button type="button" data-action="select-family" data-index="${index}" class="${index === state.family ? "active" : ""}"><strong>${e(item.name)}</strong><small>${e(item.months === null ? t("family.noExpiry") : t("family.rule", { months: item.months, days: `${item.days >= 0 ? "+" : ""}${item.days}` }))}</small></button>`).join("");
  return `<div class="admin-layout"><div class="card"><div class="card-heading"><div><h2>${e(t("family.title"))}${infoButton("family.text")}</h2></div>${button("+", "add-family", "secondary small")}</div><div class="item-list">${items || `<p class="help">${e(t("family.none"))}</p>`}</div></div>
    ${family ? `<div class="card"><div class="card-heading"><div><h2>${e(family.name)}${infoButton(["family.formula", "family.help"])}</h2></div>${button(t("family.delete"), "delete-family", "danger small")}</div>
      <div class="form-grid">${field(t("family.name"), "family", "name", family.name)}
      ${field(t("family.months"), "family", "months", family.months ?? "", { type: "number", min: 0, placeholder: t("family.monthsPlaceholder") })}
      ${field(t("family.days"), "family", "days", family.days, { type: "number" })}
      ${field(t("family.inputFormat"), "family", "input_format", family.input_format || family.date_format, { options: [["dd/mm/yyyy", "DD/MM/YYYY"], ["mm/dd/yyyy", "MM/DD/YYYY"], ["yyyy/mm/dd", "YYYY/MM/DD"]] })}
      ${dateFormatField("family.dateFormat", "date_format", family.date_format, "yyyy/mm/dd")}
      ${dateFormatField("family.expiryFormat", "expiry_format", family.expiry_format || "", t("family.sameFormat"))}
      <datalist id="date-formats">${dateFormats.map((x) => `<option value="${e(x)}"></option>`).join("")}</datalist>
      ${field(t("family.excluded"), "family", "excluded_dates", family.excluded_dates.join("\n"), { textarea: true, rows: 4, wide: true, placeholder: "2028-02-29" })}
      </div></div>` : `<div class="card">${empty(t("family.noneSelected"), t("family.noneSelectedText"), "◷")}</div>`}</div>`;
}

function customUsage(name) {
  let mappings = 0;
  for (const sku of state.settings.skus) for (const doc of sku.documents) for (const v of doc.versions) {
    mappings += v.mappings.filter((m) => m.kind === "custom" && sameName(m.argument, name)).length;
  }
  const values = state.settings.custom_values.filter((c) => !sameName(c.name, name) && tokensOf(c.expression).some((token) => sameName(token, name))).map((c) => c.name);
  return { mappings, values };
}
// Loại (nhóm) của giá trị tùy chỉnh: tên theo ngôn ngữ đang dùng, thiếu thì lấy tên còn lại.
function categories() { return (state.settings.custom_categories ||= []); }
function categoryName(category) { return (language() === "en" ? category.en || category.vi : category.vi || category.en) || "—"; }
const VIETNAMESE = /[àáạảãâầấậẩẫăằắặẳẵèéẹẻẽêềếệểễìíịỉĩòóọỏõôồốộổỗơờớợởỡùúụủũưừứựửữỳýỵỷỹđ]/i;
// Hộp thoại thêm/sửa Loại: nhập tên bằng tiếng Việt hoặc Anh, bấm Dịch để điền ngôn ngữ còn lại.
function categoryDialog(category) {
  const fields = [
    { name: "name", label: t("cat.name"), value: "", placeholder: t("cat.namePlaceholder"), required: false },
    { name: "vi", label: t("cat.vi"), value: category?.vi || "", required: false },
    { name: "en", label: t("cat.en"), value: category?.en || "", required: false },
  ];
  const translate = async (text) => invoke("translate_text", { text });
  dialog(category ? t("cat.edit") : t("cat.add"), t("cat.dialogText"), fields, async (data) => {
    let vi = String(data.vi || "").trim(); let en = String(data.en || "").trim();
    const name = String(data.name || "").trim();
    if (!vi && !en && name) {
      try { ({ vi, en } = await translate(name)); }
      catch (error) { if (VIETNAMESE.test(name)) vi = name; else en = name; toast(t("cat.translateFailed", { error }), true); }
    }
    if (!vi && !en) throw t("cat.empty");
    const clash = categories().some((c) => c !== category && ((vi && sameName(c.vi, vi)) || (en && sameName(c.en, en))));
    if (clash) throw t("cat.duplicate");
    if (category) { category.vi = vi; category.en = en; }
    else {
      const id = `c${Date.now().toString(36)}`;
      categories().push({ id, vi, en });
      const custom = state.settings.custom_values[state.custom];
      if (custom) custom.category = id;
    }
    markDirty();
  });
  const nameInput = $("#dialog-fields input[name=name]");
  const go = document.createElement("button");
  go.type = "button"; go.className = "button secondary small"; go.textContent = t("cat.translate");
  go.addEventListener("click", async () => {
    const form = $("#dialog-form");
    const text = nameInput.value.trim() || form.elements.vi.value.trim() || form.elements.en.value.trim();
    if (!text) { $("#dialog-error").textContent = t("cat.empty"); return; }
    go.disabled = true; $("#dialog-error").textContent = "";
    try { const r = await translate(text); form.elements.vi.value = r.vi; form.elements.en.value = r.en; }
    catch (error) { $("#dialog-error").textContent = t("cat.translateFailed", { error }); }
    finally { go.disabled = false; }
  });
  const row = document.createElement("span");
  row.className = "input-with-button";
  nameInput.replaceWith(row); row.append(nameInput, go);
}
// Giá trị tùy chỉnh khớp bộ lọc (tên + loại / tình trạng sử dụng).
function customMatches(custom) {
  const filter = state.customFilter;
  const words = String(filter.text || "").toLowerCase().split(/\s+/).filter(Boolean);
  if (!words.every((word) => String(custom.name || "").toLowerCase().includes(word))) return false;
  const formula = String(custom.expression || "").trim().startsWith("=");
  if (filter.kind.startsWith("cat:")) return (custom.category || "") === filter.kind.slice(4);
  switch (filter.kind) {
    case "formula": return formula;
    case "text": return !formula;
    case "used": case "unused": {
      const usage = customUsage(custom.name);
      const used = usage.mappings > 0 || usage.values.length > 0;
      return filter.kind === "used" ? used : !used;
    }
    default: return true;
  }
}
function customItems() {
  const list = state.settings.custom_values;
  const items = list.map((item, index) => [item, index]).filter(([item]) => customMatches(item)).map(([item, index]) => `<div class="list-item compact ${index === state.custom ? "active" : ""}"><button type="button" class="list-main" data-action="select-custom" data-index="${index}"><strong>${e(item.name || "—")}</strong></button><div class="list-tools">${infoText(item.expression, true)}</div></div>`).join("");
  return items || `<p class="help">${e(t(list.length ? "custom.noMatch" : "custom.none"))}</p>`;
}
function customPage() {
  const list = state.settings.custom_values;
  const custom = list[state.custom];
  let detail = `<div class="card">${empty(t("custom.noneSelected"), t("custom.noneSelectedText"), "ƒ")}</div>`;
  if (custom) {
    const usage = customUsage(custom.name);
    const solutionTokenList = solutionNames().flatMap((name) => solutionTokens.map(([prefix]) => [`{${prefix} ${name}}`, `${prefix} ${name}`]));
    const tokens = [...tokenSources.map(([, label]) => [`{${label}}`, label]), ...solutionTokenList, ...list.filter((c) => c !== custom && c.name).map((c) => [`{${c.name}}`, `${c.name} (Custom)`])];
    const unknown = tokensOf(custom.expression).filter((token) => !knownToken(token) && !customValue(token));
    detail = `<div class="card"><div class="card-heading"><div><h2>${e(custom.name || "—")}${infoButton(["custom.help", "custom.examples"])}</h2><p>${e(t("custom.usage", { mappings: usage.mappings, values: usage.values.length ? usage.values.join(", ") : "—" }))}</p></div>${button(t("custom.delete"), "delete-custom", "danger small")}</div>
      <div class="form-grid">
        <label class="field wide">${e(t("custom.name"))}<input data-scope="custom" data-field="name" data-original="${e(custom.name)}" value="${e(custom.name)}"></label>
        <label class="field wide">${e(t("custom.expression"))}<textarea id="custom-expression" class="code" data-scope="custom" data-field="expression" rows="4" placeholder="={Batch Quantity}*5%">${e(custom.expression)}</textarea></label>
        <label class="field">${e(t("custom.insert"))}<select data-scope="selection" data-field="insert-token">${selectOptions(tokens, "", t("custom.insertChoose"))}</select></label>
        <label class="field wide"><span>${e(t("cat.label"))}${infoButton("cat.help")}</span><span class="input-with-button"><select data-scope="custom" data-field="category">${selectOptions([["", t("cat.none")], ...categories().map((c) => [c.id, categoryName(c)])], custom.category || "")}</select>${button(t("cat.add"), "cat-add", "secondary small")}${button(t("cat.edit"), "cat-edit", "secondary small", custom.category ? "" : "disabled")}${button(t("cat.delete"), "cat-delete", "danger small", custom.category ? "" : "disabled")}</span></label>
        ${unknown.length ? `<div class="wide banner error">${e(t("custom.unknown", { names: unknown.join(", ") }))}</div>` : ""}
      </div></div>`;
  }
  const kinds = [["", t("custom.filterAll")], ...categories().map((c) => [`cat:${c.id}`, categoryName(c)]), ...(categories().length ? [["cat:", t("cat.none")]] : []), ["formula", t("custom.kindFormula")], ["text", t("custom.kindText")], ["used", t("custom.filterUsed")], ["unused", t("custom.filterUnused")]];
  return `<div class="admin-layout"><div class="card admin-fill"><div class="card-heading"><div><h2>${e(t("custom.title"))}${infoButton("custom.text")}</h2><p>${e(t("custom.count", { count: list.length }))}</p></div>${button("+", "add-custom", "secondary small", `title="${e(t("custom.add"))}"`)}</div>
    <div class="list-filters"><input type="search" data-scope="customfilter" data-field="text" value="${e(state.customFilter.text)}" placeholder="${e(t("custom.search"))}" aria-label="${e(t("custom.search"))}"><select data-scope="customfilter" data-field="kind" aria-label="${e(t("custom.filterKind"))}">${selectOptions(kinds, state.customFilter.kind)}</select></div>
    <div id="custom-items" class="item-list scroll-list" data-fit>${customItems()}</div></div>${detail}</div>`;
}

// Các bảng dữ liệu dung dịch: [khoá trong settings.solutions, tiêu đề, mô tả, cột [trường, nhãn, kiểu]].
const solTables = [
  ["lines", "sol.lines", "sol.linesText", [["code", "sol.code", "text"], ["line", "sol.line", "text"]]],
  ["buffers", "sol.buffers", "sol.buffersText", [["solution", "sol.solution", "text"], ["buffer", "sol.buffer", "number"]]],
  ["kit_rates", "sol.kits", "sol.kitsText", [["solution", "sol.solution", "text"], ["bag_size", "sol.bagSize", "text"], ["per_kit", "sol.perKit", "number"]]],
  ["reductions", "sol.reductions", "sol.reductionsText", [["line", "sol.line", "text"], ["family", "sol.family", "text"], ["solution", "sol.solution", "text"], ["amount", "sol.reduction", "number"]]],
  ["waters", "sol.waters", "sol.watersText", [["line", "sol.line", "text"], ["solution", "sol.solution", "text"], ["size", "sol.size", "number"], ["water", "sol.water", "number"]]],
];
const solColumns = (name) => solTables.find(([key]) => key === name)[3];
const numberText = (n) => n === null || n === undefined || Number.isNaN(n) ? "" : String(Math.round(n * 1000) / 1000);
function solRows(name) {
  const columns = solColumns(name);
  const words = String(state.solFilter[name] || "").toLowerCase().split(/\s+/).filter(Boolean);
  const list = state.settings.solutions[name];
  const rows = list.map((row, index) => [row, index]).filter(([row]) => {
    const text = columns.map(([key]) => String(row[key] ?? "")).join(" ").toLowerCase();
    return words.every((word) => text.includes(word));
  });
  const cell = (row, index, [key, label, type]) => `<td><input data-scope="sol" data-table="${name}" data-index="${index}" data-field="${key}" ${type === "number" ? 'type="number" step="any"' : ""} value="${e(row[key] ?? "")}" aria-label="${e(t(label))}"></td>`;
  const body = table([...columns.map(([, label]) => t(label)), ""], rows.map(([row, index]) => `<tr>${columns.map((column) => cell(row, index, column)).join("")}<td>${button(t("common.delete"), "sol-remove", "danger small", `data-table="${name}" data-index="${index}"`)}</td></tr>`), t(words.length ? "sol.noMatch" : "sol.empty"));
  return `${body}<p class="help">${e(t("vt.count", { shown: rows.length, total: list.length }))}</p>`;
}
function solTableCard([name, title, text]) {
  const search = name === "lines" ? "" : `<input type="search" data-scope="solfilter" data-table="${name}" value="${e(state.solFilter[name] || "")}" placeholder="${e(t("sol.filter"))}" aria-label="${e(t("sol.filter"))}">`;
  return `<div class="card"><div class="card-heading"><div><h2>${e(t(title))}${infoButton(text)}</h2></div><div class="actions">${search}${button(t("sol.addRow"), "sol-add", "secondary small", `data-table="${name}"`)}</div></div><div id="sol-table-${name}">${solRows(name)}</div></div>`;
}
function trialCard() {
  const trial = state.trial;
  const input = (key, label, placeholder, type = "text") => `<label class="field">${e(t(label))}<input data-scope="trial" data-field="${key}" type="${type}" value="${e(trial[key])}" placeholder="${e(placeholder)}"></label>`;
  let results = "";
  if (trial.results) {
    const headers = ["sol.solution", "sol.line", "sol.family", "sol.bagSize", "sol.reduction", "sol.perKit", "sol.buffer", "sol.raw", "sol.rounded", "sol.amount", "sol.water"].map((key) => t(key));
    const rows = trial.results.map((r) => {
      const c = r.calculation;
      if (!c) return `<tr class="row-warn"><td class="code">${e(r.solution)}</td><td colspan="${headers.length - 1}">${e(r.error)}</td></tr>`;
      const water = r.water === null ? `<span class="muted">${e(r.error)}</span>` : `<strong>${e(numberText(r.water))}</strong>`;
      return `<tr><td class="code">${e(r.solution)}</td><td>${e(c.line)}</td><td class="code">${e(c.family)}</td><td class="code">${e(c.bag_size)}</td>${[c.reduction, c.per_kit, c.buffer, c.raw, c.rounded].map((n) => `<td>${e(numberText(n))}</td>`).join("")}<td><strong>${e(numberText(c.amount))}</strong></td><td>${water}</td></tr>`;
    });
    results = table(headers, rows, t("sol.noSolutions"));
  }
  return `<div class="card"><div class="card-heading"><div><h2>${e(t("sol.trial"))}${infoButton("sol.trialText")}</h2></div>${button(t("sol.trialRun"), "sol-trial", "primary small")}</div>
    <div class="form-grid">${input("sku", "sol.trialSku", "51XY456E01")}${input("lot", "sol.trialLot", "261125B151")}${input("quantity", "sol.trialQuantity", "10500", "number")}</div>${results}</div>`;
}
// Danh sách mục bên trái + nội dung mục đang chọn bên phải (Dung dịch, Windchill).
function sectionLayout(title, sections, current, actionName) {
  const items = sections.map(([key, label, detail]) => `<button type="button" data-action="${actionName}" data-value="${e(key)}" class="${key === current ? "active" : ""}"><strong>${e(label)}</strong>${detail ? `<small>${e(detail)}</small>` : ""}</button>`).join("");
  return `<div class="card"><div class="card-heading"><div><h2>${e(title)}</h2></div></div><div class="item-list">${items}</div></div>`;
}
function solutionPage() {
  const data = state.settings.solutions;
  if (!data) return "";
  const rows = (key) => t("sol.rowCount", { count: data[key].length });
  const sections = [["general", t("sol.general"), t("sol.generalText")], ["trial", t("sol.trial"), ""], ...solTables.map(([key, title]) => [key, t(title), rows(key)])];
  const current = sections.some(([key]) => key === state.solSection) ? state.solSection : "general";
  let detail;
  if (current === "general") {
    detail = `<div class="card"><div class="card-heading"><div><h2>${e(t("sol.title"))}${infoButton("sol.text")}</h2></div>${button(t("sol.import"), "sol-import", "secondary small")}</div>
      <div class="form-grid two">${field(t("sol.position"), "solset", "lot_line_position", data.lot_line_position, { type: "number", min: 1 })}${field(t("sol.loss"), "solset", "loss_percent", numberText(data.loss_percent), { type: "number", min: 0 })}</div>
      <div class="section-title"><h3>${e(t("sol.formulaTitle"))}${infoButton(["sol.formula1", "sol.formula2", "sol.formula3", "sol.formula4", "sol.help"], true)}</h3></div></div>`;
  } else if (current === "trial") {
    detail = trialCard();
  } else {
    detail = solTableCard(solTables.find(([key]) => key === current));
  }
  return `<div class="admin-layout">${sectionLayout(t("sol.title"), sections, current, "sol-section")}${detail}</div>`;
}
function windchillPage() {
  const a = automation();
  const steps = (kind) => t("auto.stepCount", { count: a[kind].steps.length });
  const modes = { manual_all: "upd.manualAll", manual_each: "upd.manualEach", auto_startup: "upd.autoStartup", auto_schedule: "upd.autoSchedule" };
  const sections = [["connect", t("auto.title"), ""], ["update", t("upd.title"), t(modes[a.update?.mode] || "upd.manualAll")], ["sku_check", t("auto.skuCheckTitle"), steps("sku_check")], ["doc_check", t("auto.docCheckTitle"), steps("doc_check")], ["download", t("auto.downloadTitle"), steps("download")]];
  const current = sections.some(([key]) => key === state.windchillSection) ? state.windchillSection : "connect";
  const detail = current === "connect"
    ? `<div class="card"><div class="card-heading"><div><h2>${e(t("auto.title"))}${infoButton("auto.text")}</h2></div>${button(t("auto.openLogin"), "automation-open", "secondary small", anyScriptUrl() ? "" : "disabled")}</div>
      <p class="muted">${e(t("auto.connectText"))}</p></div>`
    : current === "update" ? updatePolicyCard() : scriptCard(current);
  return `<div class="admin-layout">${sectionLayout("Windchill", sections, current, "windchill-section")}${detail}</div>`;
}

function adminPage() {
  return `${heading(t("admin.kicker"), t("page.admin"), t("admin.description"), `<span id="dirty-badge" class="pill ${state.dirty ? "warn" : "muted"}">${e(state.dirty ? t("admin.unsaved") : t("admin.saved"))}</span>${button(t("admin.save"), "save", "primary", state.working ? "disabled" : "")}`)}
    <div class="tabs"><button class="${state.tab === "sku" ? "active" : ""}" data-action="tab-sku">${e(t("admin.tabSku"))}</button><button class="${state.tab === "family" ? "active" : ""}" data-action="tab-family">${e(t("admin.tabFamily"))}</button><button class="${state.tab === "custom" ? "active" : ""}" data-action="tab-custom">${e(t("admin.tabCustom"))}</button><button class="${state.tab === "solution" ? "active" : ""}" data-action="tab-solution">${e(t("admin.tabSolution"))}</button><button class="${state.tab === "windchill" ? "active" : ""}" data-action="tab-windchill">Windchill</button><button class="${state.tab === "log" ? "active" : ""}" data-action="tab-log">${e(t("admin.tabLog"))}</button></div>
    ${state.tab === "sku" ? `<div class="admin-layout"><div class="stack admin-stack">${skuList()}${docList()}</div>${skuDetails()}</div>` : state.tab === "custom" ? customPage() : state.tab === "solution" ? solutionPage() : state.tab === "windchill" ? windchillPage() : state.tab === "log" ? logPage() : familyPage()}`;
}

// Cập nhật các chuỗi tĩnh trong index.html theo ngôn ngữ hiện tại.
function applyStaticText() {
  document.documentElement.lang = language();
  document.querySelectorAll("[data-i18n]").forEach((node) => { node.textContent = t(node.dataset.i18n); });
  document.querySelectorAll("[data-i18n-label]").forEach((node) => { node.setAttribute("aria-label", t(node.dataset.i18nLabel)); });
  const langButton = $("#lang-toggle");
  langButton.textContent = language() === "en" ? "VI" : "EN";
  langButton.setAttribute("aria-label", t("lang.toggle"));
  setTheme(document.documentElement.dataset.theme === "dark" ? "dark" : "light");
}

// Chân sidebar: phiên bản app và trạng thái bản mới (ngoài #content).
function renderVersionBadge() {
  const box = $("#version-badge");
  if (!box) return;
  const u = state.update;
  const dot = u.status === "newer" ? "warn" : u.status === "error" ? "muted" : "";
  let line;
  if (u.status === "checking") line = `<span>${e(t("upd2.checking"))}</span>`;
  else if (u.status === "installing") line = `<span>${e(t("upd2.installing"))}</span>`;
  else if (u.status === "newer") line = `<span class="update-new">${e(t("upd2.newer", { version: u.info.latest }))}${u.info.notes ? infoText(u.info.notes) : ""}</span>${button(t("upd2.install"), "update-install", "primary small")}`;
  else if (u.status === "error") line = `<button type="button" class="link-button" data-action="update-check" title="${e(u.error)}">${e(t("upd2.failed"))}</button>`;
  else line = `<button type="button" class="link-button" data-action="update-check">${e(t("upd2.latest"))}</button>`;
  box.innerHTML = `<div class="status-dot ${dot}"></div><div class="version-info"><button type="button" class="version-name" data-action="whats-new" title="${e(t("whatsNew.hint"))}">DHR Auto Print ${e(u.current ? `v${u.current}` : "")}</button>${line}</div>`;
}
// Markdown tối giản của mục CHANGELOG: `###`, gạch đầu dòng (dòng nối thụt lề), **đậm**, `code`.
function notesHtml(markdown) {
  const inline = (text) => e(text).replace(/\*\*(.+?)\*\*/g, "<strong>$1</strong>").replace(/`([^`]+)`/g, "<code>$1</code>");
  const out = [];
  let item = null, paragraph = null, inList = false;
  const flush = () => {
    if (item !== null) { out.push(`<li>${inline(item)}</li>`); item = null; }
    if (paragraph !== null) { out.push(`<p>${inline(paragraph)}</p>`); paragraph = null; }
  };
  const closeList = () => { flush(); if (inList) { out.push("</ul>"); inList = false; } };
  for (const raw of String(markdown || "").split(/\r?\n/)) {
    const line = raw.trim();
    if (!line) { flush(); continue; }
    const heading = line.match(/^#{3,6}\s+(.*)$/);
    if (heading) { closeList(); out.push(`<h4>${inline(heading[1])}</h4>`); continue; }
    const bullet = line.match(/^[-*]\s+(.*)$/);
    if (bullet) { flush(); if (!inList) { out.push("<ul>"); inList = true; } item = bullet[1]; continue; }
    if (item !== null) item += ` ${line}`;
    else if (paragraph !== null) paragraph += ` ${line}`;
    else { closeList(); paragraph = line; }
  }
  closeList();
  return out.join("");
}
// Hộp thoại "Có gì mới" của phiên bản đang chạy.
function showWhatsNew(info) {
  return new Promise((resolve) => {
    const node = $("#dialog");
    if (node.open) { resolve(); return; }
    $("#dialog-title").textContent = t("whatsNew.title", { version: info.version });
    $("#dialog-description").textContent = info.notes ? "" : t("whatsNew.empty");
    $("#dialog-error").textContent = "";
    $("#dialog-fields").innerHTML = info.notes ? `<div class="notes">${notesHtml(info.notes)}</div>` : "";
    const actions = node.querySelector(".dialog-actions");
    const defaults = [...actions.children];
    defaults.forEach((b) => { b.hidden = true; });
    const close = document.createElement("button");
    close.type = "button"; close.className = "button primary"; close.textContent = t("whatsNew.close");
    close.addEventListener("click", () => node.close());
    actions.append(close);
    $("#dialog-form").onsubmit = (event) => event.preventDefault();
    node.addEventListener("close", () => {
      close.remove(); defaults.forEach((b) => { b.hidden = false; });
      $("#dialog-fields").replaceChildren();
      resolve();
    }, { once: true });
    node.showModal();
    close.focus();
  });
}
async function openWhatsNew() {
  await showWhatsNew(await invoke("whats_new", { lang: language() }));
}
// Lần đầu mở phiên bản mới (vừa tự cập nhật, hoặc khác phiên bản đã lưu lần trước): hiện "Có gì mới".
async function whatsNewOnStart() {
  const key = "dhr.lastVersion";
  // Ghi chú theo ngôn ngữ giao diện hiện tại (CHANGELOG có phần tiếng Anh sau `<!-- en -->`).
  const info = await invoke("whats_new", { lang: language() });
  let last = null;
  try { last = localStorage.getItem(key); } catch { /* không có localStorage */ }
  try { localStorage.setItem(key, info.version); } catch { /* bỏ qua */ }
  if (info.notes && (info.updated || (last && last !== info.version))) await showWhatsNew(info);
}
async function checkUpdate() {
  state.update.status = "checking"; renderVersionBadge();
  try {
    if (!state.update.current) state.update.current = await invoke("app_version");
    const info = await invoke("check_update");
    state.update.info = info; state.update.current = info.current;
    state.update.status = info.newer ? "newer" : "latest";
  } catch (error) { state.update.status = "error"; state.update.error = String(error); }
  renderVersionBadge();
}
async function installUpdate() {
  const info = state.update.info;
  if (!info?.newer) return;
  if (state.automationRunning || state.working) throw t("auto.busy");
  const text = t(state.dirty ? "upd2.confirmDirty" : "upd2.confirm", { current: info.current, version: info.latest });
  if (await choice(t("upd2.title"), text, [["install", t("upd2.install")]]) !== "install") return;
  state.update.status = "installing"; renderVersionBadge();
  try { await invoke("install_update", { url: info.url }); }
  catch (error) { state.update.status = "newer"; renderVersionBadge(); throw error; }
}
let renderedView = "";
// Đường dẫn chỉ số con từ `root` đến `node`, để tìm lại phần tử tương ứng sau khi render lại.
function nodePath(root, node) {
  const path = [];
  for (let el = node; el && el !== root; el = el.parentElement) path.unshift(Array.prototype.indexOf.call(el.parentElement.children, el));
  return path.join(".");
}
function saveScrolls(root) {
  const saved = { window: window.scrollY, nodes: [] };
  root.querySelectorAll("*").forEach((node) => { if (node.scrollTop > 0) saved.nodes.push([nodePath(root, node), node.scrollTop]); });
  return saved;
}
function restoreScrolls(root, saved) {
  for (const [path, top] of saved.nodes) {
    let node = root;
    for (const i of path.split(".")) node = node?.children[Number(i)];
    if (node) node.scrollTop = top;
  }
  if (saved.window) window.scrollTo(window.scrollX, saved.window);
}
function render() {
  renderVersionBadge();
  document.querySelectorAll("#nav button").forEach((node) => {
    const active = node.dataset.page === state.page;
    node.classList.toggle("active", active);
    if (active) node.setAttribute("aria-current", "page"); else node.removeAttribute("aria-current");
  });
  $("#breadcrumb").textContent = t(`page.${state.page}`);
  if (!state.ready) {
    $("#content").innerHTML = `${heading("DHR Auto Print", t("load.title"), t("load.description"))}<div class="card">${state.loading ? `<p class="help">${e(t("load.loading"))}</p>` : `<div class="banner error">${e(state.loadError)}</div><div class="actions">${button(t("load.retry"), "retry-load", "secondary")}</div>`}</div>`;
    return;
  }
  closeInfo();
  const content = $("#content");
  // Cùng trang/tab: giữ vị trí cuộn của các vùng cuộn (cột Quản trị, danh sách, bảng).
  const view = `${state.page}|${state.tab}`;
  const scrolls = view === renderedView ? saveScrolls(content) : null;
  renderedView = view;
  content.innerHTML = ({ overview, input: inputPage, queue: queuePage, admin: adminPage, versions: versionsPage, presets: presetsPage, backup: backupPage })[state.page]();
  fitLayout();
  fitLists(content);
  if (scrolls) restoreScrolls(content, scrolls);
  $("#content").inert = state.working;
  if (state.focusAfterRender) {
    const target = document.querySelector(state.focusAfterRender);
    state.focusAfterRender = null;
    if (target) {
      target.scrollIntoView({ block: "center" });
      target.focus({ preventScroll: true });
    }
  }
}

// Đọc số trang từng sheet từ template (Excel xuất PDF); sheet bị cắt ngang thì đề nghị sửa.
async function readPageCounts(v) {
  const sheets = v.sheets.filter((s) => s.name);
  const read = async () => {
    state.working = true; render();
    try {
      const pages = sheets.filter((s) => s.page).map((s) => ({ sheet: s.name, setup: s.page }));
      return await invoke("count_template_pages", { path: v.template, sheets: sheets.map((s) => s.name), pages });
    } finally { state.working = false; render(); }
  };
  toast(t("sheets.readingPages"));
  let counts = await read();
  const wide = counts.filter((c) => c.overflow);
  if (wide.length) {
    const answer = await choice(t("sheets.overflowTitle"), t("sheets.overflowText", { sheets: wide.map((c) => `${c.sheet} (${c.count})`).join(", ") }), [["keep", t("sheets.overflowKeep")], ["fit", t("sheets.overflowFit")]]);
    if (answer === "cancel") return;
    if (answer === "fit") {
      for (const c of wide) {
        const sheet = sheets.find((s) => s.name === c.sheet);
        sheet.page = { ...(sheet.page || emptyPage()), fit: "pages", fit_wide: 1, fit_tall: null, scale: null };
      }
      markDirty();
      counts = await read();
    }
  }
  for (const c of counts) sheets.find((s) => s.name === c.sheet).page_count = c.count;
  markDirty();
  toast(t("sheets.pagesRead", { total: counts.reduce((sum, c) => sum + c.count, 0), detail: counts.map((c) => c.count).join(" + ") }));
}

async function saveSettings() {
  state.working = true; render();
  try {
    const saved = await invoke("save_settings", { value: { revision: state.revision, settings: state.settings } });
    state.settings = saved.settings; state.persistedSettings = structuredClone(saved.settings); state.revision = saved.revision; state.dirty = false;
    state.versionTables = { sku: null, document: null }; state.autoMark = "";
    resetQueue();
  } finally { state.working = false; }
}
// Cảnh báo của lần in/xuất PDF (vd đã đánh số trang lại khi in).
function resultWarnings(r) { return (r.warnings || []).map((warning) => `<div class="banner">${e(warning)}</div>`).join(""); }
// Lưu Preset của một SKU; lỗi thì trả cấu hình về như cũ.
async function savePrintSets(code, change) {
  const sku = state.settings.skus.find((s) => s.code === code);
  const before = sku.print_sets || [];
  sku.print_sets = change(before);
  try { await saveSettings(); } catch (error) { sku.print_sets = before; throw error; }
}
// Preset đổi tên/xóa: cập nhật lựa chọn đang dùng ở Danh sách in.
function presetChanged(code, oldName, newName) {
  for (const batch of state.batches) {
    const s = batchScope(batch.number);
    if (batch.sku === code && sameName(s.set, oldName)) s.set = newName;
  }
}
// Thêm (preset = null) hoặc sửa một Preset; lưu ngay vào cấu hình.
function presetDialog(code, preset) {
  const documents = savedSku(code).documents;
  dialog(preset ? t("preset.edit") : t("preset.add"), t("preset.dialogText", { sku: code }), [
    { name: "name", label: t("scope.setName"), value: preset?.name || "" },
    { type: "heading", label: t("preset.documents") },
    ...documents.map((d, i) => ({ type: "checkbox", name: `doc:${i}`, checked: !preset || preset.documents.includes(d.number), label: `${d.number} · ${d.name}` })),
    { type: "heading", label: "Mixing Lot" },
    { type: "checkbox", name: "mixing", checked: preset?.require_mixing !== false, label: t("scope.requireMixing") },
  ], async (data) => {
    const next = { name: data.name.trim(), documents: documents.filter((d, i) => data[`doc:${i}`]).map((d) => d.number), require_mixing: Boolean(data.mixing) };
    if (!next.name) throw t("scope.setName");
    if (!next.documents.length) throw t("scope.empty");
    if ((savedSku(code).print_sets || []).some((x) => x.name !== preset?.name && sameName(x.name, next.name))) throw t("preset.duplicate", { name: next.name });
    await savePrintSets(code, (sets) => preset ? sets.map((x) => (x.name === preset.name ? next : x)) : [...sets, next]);
    // Nội dung đổi: batch đang dùng Preset giữ nguyên lựa chọn, chỉ bỏ tên Preset.
    if (preset) presetChanged(code, preset.name, preset.documents.join("|") === next.documents.join("|") && (preset.require_mixing !== false) === next.require_mixing ? next.name : "");
    toast(t("scope.setSaved", { name: next.name }));
  });
}
function presetTable() {
  const text = state.presetFilter.trim().toLowerCase();
  const rows = state.persistedSettings.skus.flatMap((sku) => (sku.print_sets || []).map((preset, index) => ({ sku, preset, index })))
    .filter(({ sku, preset }) => !text || [sku.code, preset.name, ...preset.documents].some((x) => x.toLowerCase().includes(text)))
    .map(({ sku, preset, index }) => {
      // Tài liệu đã bị xóa khỏi SKU: hộp thoại Sửa không hiện chúng nên cảnh báo ngay trên bảng.
      const gone = preset.documents.filter((number) => !sku.documents.some((d) => d.number === number)).length;
      const warning = gone ? ` <span class="pill danger">${e(t("preset.goneCount", { count: gone }))}</span>` : "";
      const at = `data-sku="${e(sku.code)}" data-index="${index}"`;
      return `<tr><td>${e(sku.code)}</td><td><strong>${e(preset.name)}</strong>${warning}</td><td>${e(t(preset.require_mixing === false ? "common.no" : "common.yes"))}</td><td><div class="actions">${button(t("preset.editButton"), "preset-edit", "secondary small", at)}${button(t("common.delete"), "preset-delete", "danger small", at)}</div></td></tr>`;
    });
  return table(["SKU", "Preset", t("scope.requireMixing"), ""], rows, t(text ? "preset.noMatch" : "scope.noSets"));
}
function presetsPage() {
  return `${heading(t("preset.kicker"), t("page.presets"), t("preset.description"), button(t("preset.add"), "preset-add", "primary", state.working ? "disabled" : ""))}
    <div class="card"><input type="search" class="list-search" data-scope="presetfilter" value="${e(state.presetFilter)}" placeholder="${e(t("preset.search"))}" aria-label="${e(t("preset.search"))}"><div id="preset-table">${presetTable()}</div></div>`;
}
function resetQueue() { state.preview = null; state.printResult = null; }
function resetDocSelection() { state.doc = 0; state.version = 0; }
function indexOf(button) { return Number(button.dataset.index); }
// Đổi chỗ hai phần tử của danh sách; trả false nếu chỉ số nằm ngoài danh sách.
function swapItems(list, i, j) {
  if (!(i >= 0 && j >= 0 && i < list.length && j < list.length) || i === j) return false;
  [list[i], list[j]] = [list[j], list[i]];
  return true;
}
// Nút ↑/↓ đổi thứ tự một dòng (khóa ở đầu/cuối danh sách).
function moveButtons(up, down, index, count, extra = "") {
  return button("↑", up, "secondary small", `data-index="${index}" ${extra} ${index ? "" : "disabled"} title="${e(t("common.moveUp"))}"`)
    + button("↓", down, "secondary small", `data-index="${index}" ${extra} ${index < count - 1 ? "" : "disabled"} title="${e(t("common.moveDown"))}"`);
}

async function action(name, node) {
  switch (name) {
    case "retry-load": await loadSettings(); return;
    case "go-input": navigate("input"); return;
    case "go-queue": navigate("queue"); return;
    case "tab-sku": state.tab = "sku"; break;
    case "tab-family": state.tab = "family"; break;
    case "tab-custom": state.tab = "custom"; break;
    case "tab-solution": state.tab = "solution"; break;
    case "sol-add": {
      const name = node.dataset.table;
      state.settings.solutions[name].push(Object.fromEntries(solColumns(name).map(([key, , type]) => [key, type === "number" ? null : ""])));
      state.solFilter[name] = "";
      const index = state.settings.solutions[name].length - 1;
      state.focusAfterRender = `[data-scope="sol"][data-table="${name}"][data-index="${index}"]`;
      markDirty(); break;
    }
    case "sol-remove": state.settings.solutions[node.dataset.table].splice(indexOf(node), 1); markDirty(); break;
    case "sol-import": {
      const tables = await invoke("import_solution_tables");
      if (!tables) return;
      const found = solTables.filter(([key]) => tables[key]);
      const summary = found.map(([key, title]) => `${t(title)}: ${tables[key].length}`).join(" · ");
      if (await choice(t("sol.importTitle"), t("sol.importConfirm", { summary }), [["apply", t("sol.importApply")]]) !== "apply") return;
      for (const [key] of found) state.settings.solutions[key] = tables[key];
      state.solFilter = {};
      markDirty(); toast(t("sol.imported", { summary })); break;
    }
    case "sol-trial": {
      const trial = state.trial;
      if (!trial.sku.trim() || !trial.lot.trim() || trial.quantity === "") throw t("sol.trialMissing");
      trial.results = null;
      trial.results = await invoke("solution_preview", { data: state.settings.solutions, sku: trial.sku.trim(), lot: trial.lot.trim(), quantity: Number(trial.quantity) });
      break;
    }
    case "tab-windchill": state.tab = "windchill"; break;
    case "vtab-sku": case "vtab-document": state.versionTab = name.slice(5); state.versionTables[state.versionTab] = null; break;
    case "version-table-refresh": state.versionTables[node.dataset.kind] = null; await refreshVersionStatus(); break;
    case "sol-section": state.solSection = node.dataset.value; break;
    case "windchill-section": state.windchillSection = node.dataset.value; break;
    case "info": showInfo(node); return;
    case "update-check": await checkUpdate(); return;
    case "whats-new": await openWhatsNew(); return;
    case "update-install": await installUpdate(); return;
    case "copy-text": await copyText(node.dataset.copy); return;
    case "tab-log": state.tab = "log"; loadLog(); break;
    case "backup-export": await exportBackup(); break;
    case "backup-pick": {
      const info = await invoke("inspect_backup");
      if (!info) return;
      Object.assign(state.backup, { info, dest: "", result: null });
      break;
    }
    case "backup-dest": {
      const picked = await invoke("pick_template_folder");
      if (!picked) return;
      state.backup.dest = picked.path; break;
    }
    case "backup-restore": await restoreBackup(); break;
    case "log-refresh": loadLog(); break;
    case "log-preset": state.log.preset = node.dataset.value; state.log.from = ""; state.log.to = ""; loadLog(); break;
    case "update-versions": await updateVersions(node.dataset.kind); break;
    case "update-all-versions": await updateAllVersions(); break;
    case "import-versions": {
      const kind = node.dataset.kind;
      const status = await invoke("import_versions_file", { kind });
      if (status) { state.versionStatus = { ...state.versionStatus, [kind]: status }; reloadVersionTable(kind); toast(t("ver.imported", { kind: kindLabel(kind), count: status.count })); }
      break;
    }
    case "automation-stop": await invoke("automation_stop"); return;
    case "pick-export-folder": {
      const folder = await invoke("pick_pdf_folder");
      if (folder) { automation().export_folder = folder; markDirty(); }
      break;
    }
    case "automation-open": await invoke("automation_open", { url: anyScriptUrl() }); return;
    case "step-add": {
      const script = automation()[node.dataset.script];
      script.steps.push({ label: "", element: "", action: script.steps.length || script.url ? "click" : "open", value: "", timeout: null });
      state.focusAfterRender = `[data-scope="step"][data-script="${node.dataset.script}"][data-index="${script.steps.length - 1}"][data-field="label"]`;
      markDirty(); break;
    }
    case "step-remove": automation()[node.dataset.script].steps.splice(indexOf(node), 1); markDirty(); break;
    case "step-up": case "step-down": {
      const i = indexOf(node);
      if (swapItems(automation()[node.dataset.script].steps, i, name === "step-up" ? i - 1 : i + 1)) markDirty();
      break;
    }
    case "doc-up": case "doc-down": {
      const i = indexOf(node); const j = name === "doc-up" ? i - 1 : i + 1;
      if (swapItems(selectedSku().documents, i, j)) {
        // Tài liệu đang chọn vẫn được chọn sau khi đổi chỗ.
        if (state.doc === i) state.doc = j; else if (state.doc === j) state.doc = i;
        markDirty();
      }
      break;
    }
    case "map-up": case "map-down": {
      const i = indexOf(node);
      if (swapItems(selectedVersion().mappings, i, name === "map-up" ? i - 1 : i + 1)) markDirty();
      break;
    }
    case "step-find": {
      const script = automation()[node.dataset.script];
      const step = script.steps[indexOf(node)];
      const count = await runAutomation(() => invoke("automation_highlight", { url: scriptUrl(script), element: step.element }));
      toast(count ? t("auto.found", { count }) : t("auto.notFound"), !count);
      break;
    }
    case "script-test": {
      const kind = node.dataset.script;
      const sku = selectedSku(); const doc = selectedDoc();
      const script = automation()[kind];
      const used = new Set(tokensOf([script.url, ...script.steps.map((step) => step.value)].join(" ")).map((token) => token.toLowerCase()));
      const fields = [
        { name: "SKU", label: "{SKU}", value: sku?.code || "", required: false },
        { name: "Document Number", label: "{Document Number}", value: doc?.number || "", required: false },
        { name: "Version", label: "{Version}", value: doc?.active_version || "", required: false },
        { name: "Revision", label: "{Revision}", value: (doc?.active_version || "").split(".")[0], required: false },
      ].filter((f) => used.has(f.name.toLowerCase()));
      const start = (sample) => {
        const a = automation();
        runAutomation(() => invoke("automation_test", { kind, script: a[kind], columns: a[kind].columns || defaultColumns(), sample }))
          .then((result) => toast(kind !== "download" ? t("auto.testCheckDone", { files: result.files.join(", "), rows: result.rows }) : t("auto.testDownloadDone", { files: result.files.join(", ") })))
          .catch((error) => toast(error, true));
      };
      // Script không dùng biến (vd tìm kiếm đã lưu trong Windchill): chạy ngay, không hỏi.
      if (!fields.length) { start({}); return; }
      dialog(t("auto.testTitle"), t("auto.testText"), fields, (data) => {
        const sample = Object.fromEntries(Object.entries(data).filter(([, value]) => value));
        setTimeout(() => start(sample));
      }); return;
    }
    case "select-custom": state.custom = indexOf(node); state.customCaret = null; break;
    case "add-custom":
      dialog(t("custom.add"), t("custom.addText"), [{ name: "name", label: t("custom.name") }, { name: "expression", label: t("custom.expression"), placeholder: "={Batch Quantity}*5%" }], ({ name, expression }) => {
        name = name.trim();
        if (!name || /[{}]/.test(name) || tokenKind(name) || customValue(name)) throw t("custom.invalidName");
        const filter = state.customFilter.kind;
        state.settings.custom_values.push({ name, expression: expression.trim(), category: filter.startsWith("cat:") ? filter.slice(4) : "" });
        state.custom = state.settings.custom_values.length - 1; state.customCaret = null; markDirty();
      }); return;
    case "cat-add": categoryDialog(null); return;
    case "cat-edit": {
      const category = categories().find((c) => c.id === state.settings.custom_values[state.custom]?.category);
      if (category) categoryDialog(category);
      return;
    }
    case "cat-delete": {
      const custom = state.settings.custom_values[state.custom];
      const category = categories().find((c) => c.id === custom?.category);
      if (!category) return;
      const others = state.settings.custom_values.filter((c) => c !== custom && c.category === category.id).map((c) => c.name);
      if (others.length) throw t("cat.inUse", { values: others.join(", ") });
      dialog(t("cat.delete"), t("cat.deleteText", { name: categoryName(category) }), [], () => {
        custom.category = "";
        state.settings.custom_categories = categories().filter((c) => c !== category);
        if (state.customFilter.kind === `cat:${category.id}`) state.customFilter.kind = "";
        markDirty();
      }); return;
    }
    case "delete-custom": {
      const custom = state.settings.custom_values[state.custom];
      const usage = customUsage(custom.name);
      if (usage.mappings || usage.values.length) throw t("custom.inUse", { mappings: usage.mappings, values: usage.values.join(", ") || "—" });
      dialog(t("custom.delete"), t("custom.deleteText", { name: custom.name }), [], () => {
        state.settings.custom_values.splice(state.custom, 1); state.custom = Math.max(0, state.custom - 1); markDirty();
      }); return;
    }
    case "relink-templates": {
      const picked = await invoke("pick_template_folder");
      if (!picked) return;
      const result = relinkTemplates(selectedSku(), picked.path, picked.files);
      if (result.updated) markDirty();
      const message = result.updated ? t("relink.done", { count: result.updated, folder: picked.path }) : t("relink.none");
      toast(result.missing.length ? `${message} ${t("relink.missing", { count: result.missing.length, files: result.missing.join("; ") })}` : message, result.missing.length > 0);
      break;
    }
    case "select-sku": state.sku = indexOf(node); resetDocSelection(); break;
    case "select-doc": state.doc = indexOf(node); state.version = 0; break;
    case "select-family": state.family = indexOf(node); break;
    case "import-file": {
      let batches;
      try { batches = await invoke("import_excel"); }
      catch (error) { state.batches = []; resetQueue(); throw error; }
      if (batches) { state.batches = batches; state.scope = {}; resetQueue(); toast(t("input.done", { count: batches.length })); }
      break;
    }
    case "import-paste":
      try { state.batches = await invoke("import_paste", { text: state.paste }); }
      catch (error) { state.batches = []; resetQueue(); throw error; }
      state.scope = {}; resetQueue(); toast(t("input.done", { count: state.batches.length })); break;
    case "preview":
      if (state.automationRunning) throw t("auto.busy");
      if (scopeEmpty()) throw t("scope.empty");
      if (!(await versionGate())) break;
      {
        const printed = await invoke("reprint_check", { scope: scopeRequest() });
        if (!printed.length) { await runPreview(scopeRequest(), ""); break; }
        const list = printed.slice(0, 8).map((p) => `${p.batch} / ${p.document} (${p.issue_date})`).join("; ") + (printed.length > 8 ? ` ${t("reprint.more", { count: printed.length - 8 })}` : "");
        dialog(t("reprint.title"), t("reprint.text", { list }), [
          { name: "reason", label: t("reprint.reason") },
          { name: "issue", label: "Issue Date", options: [["", t("reprint.choose")], ["original", t("reprint.original")], ["today", t("reprint.today")]], value: "" },
        ], ({ reason, issue }) => {
          if (!reason.trim()) throw t("reprint.needReason");
          if (!issue) throw t("reprint.needIssue");
          const dates = issue === "original" ? Object.fromEntries(printed.map((p) => [`${p.batch}|${p.document}`, p.issue_date])) : {};
          setTimeout(() => runPreview(scopeRequest(dates), reason.trim()).catch((error) => toast(error, true)));
        }); return;
      }
    case "scope-all": case "scope-none": {
      const batch = state.batches[indexOf(node)];
      setScopeDocs(batch, () => name === "scope-all"); batchScope(batch.number).set = ""; scopeChanged(); break;
    }
    case "scope-save-set": {
      if (state.dirty) throw t("scope.saveFirst");
      const batch = state.batches[indexOf(node)];
      const documents = scopeDocs(batch).map((d) => d.number);
      if (!documents.length) throw t("scope.empty");
      dialog(t("scope.saveSet"), t("scope.saveSetText", { sku: batch.sku, documents: documents.join(", ") }), [{ name: "name", label: t("scope.setName"), value: batchScope(batch.number).set }], async (data) => {
        const setName = data.name.trim();
        if (!setName) throw t("scope.setName");
        await savePrintSets(batch.sku, (sets) => [...sets.filter((x) => !sameName(x.name, setName)), { name: setName, documents, require_mixing: !(batchScope(batch.number).blank && scopeUsesMixing(batch)) }]);
        batchScope(batch.number).set = setName; toast(t("scope.setSaved", { name: setName }));
      }); return;
    }
    case "scope-delete-set": {
      if (state.dirty) throw t("scope.saveFirst");
      const batch = state.batches[indexOf(node)];
      const setName = batchScope(batch.number).set;
      dialog(t("scope.deleteSet"), t("scope.deleteSetText", { name: setName }), [], async () => {
        await savePrintSets(batch.sku, (sets) => sets.filter((x) => !sameName(x.name, setName)));
        presetChanged(batch.sku, setName, "");
      }); return;
    }
    case "preset-add": {
      if (state.dirty) throw t("scope.saveFirst");
      const skus = state.settings.skus.filter((s) => s.documents.length);
      if (!skus.length) throw t("preset.noSku");
      dialog(t("preset.add"), t("preset.addText"), [{ name: "sku", label: "SKU", options: skus.map((s) => [s.code, s.code]), value: skus[0].code }], (data) => { setTimeout(() => presetDialog(data.sku, null)); }); return;
    }
    case "preset-edit": case "preset-delete": {
      if (state.dirty) throw t("scope.saveFirst");
      const { sku } = node.dataset;
      const preset = savedSku(sku).print_sets[indexOf(node)];
      if (name === "preset-edit") { presetDialog(sku, preset); return; }
      dialog(t("scope.deleteSet"), t("scope.deleteSetText", { name: preset.name }), [], async () => {
        await savePrintSets(sku, (sets) => sets.filter((x) => x.name !== preset.name));
        presetChanged(sku, preset.name, "");
      }); return;
    }
    case "history-search": await loadHistory(); break;
    case "history-reprint": {
      const run = state.history.runs[indexOf(node)];
      state.batches = structuredClone(run.batches);
      // Chưa tick tài liệu nào: người dùng chọn đúng tài liệu cần in lại.
      state.scope = Object.fromEntries(state.batches.map((b) => [b.number, { all: false, docs: {}, blank: false, set: "" }]));
      resetQueue(); navigate("queue"); toast(t("history.loaded")); return;
    }
    case "select-all-jobs": case "select-no-jobs":
      state.printSelection = (state.preview?.plan.jobs || []).map(() => name === "select-all-jobs");
      break;
    case "print": {
      const jobs = selectedJobs();
      if (!jobs.length) throw t("queue.noneSelected");
      dialog(t("queue.confirmTitle"), t("queue.confirmText", { count: jobs.length, printer: state.preview.printer }), [], async () => {
        state.working = true; render();
        try {
          state.printResult = await invoke("print_preview", { pdfFolder: null, jobs, merge: false, printer: null });
          state.preview = null;
        } catch (error) {
          state.preview = null;
          throw `${error}\n${t("queue.printStarted")}`;
        } finally { state.working = false; }
      }); return;
    }
    case "export-pdf": {
      const jobs = selectedJobs();
      if (!jobs.length) throw t("queue.noneSelected");
      const folder = await invoke("pick_pdf_folder");
      if (!folder) return;
      state.working = true; render();
      // Bản xem trước được giữ lại để xuất lại hoặc in ngay ra máy in thật.
      try {
        const result = await invoke("print_preview", { pdfFolder: folder, jobs, merge: state.pdfMerge, printer: null });
        state.printResult = { ...result, pdf: true, folder };
        if (result.ok) { state.pdfExported = true; toast(t("queue.pdfDone", { count: result.sent.length })); }
      } finally { state.working = false; }
      break;
    }
    case "print-after-pdf": {
      const jobs = selectedJobs();
      if (!jobs.length) throw t("queue.noneSelected");
      if (pdfPrinterVirtual()) throw t("queue.pdfPrinterVirtual");
      const name = state.pdfPrinter.slice("printer:".length);
      const fallback = (Array.isArray(state.printers) ? state.printers : []).find((p) => p.default);
      dialog(t("queue.confirmTitle"), t("queue.confirmText", { count: jobs.length, printer: name || fallback?.name || t("queue.defaultPrinter") }), [], async () => {
        state.working = true; render();
        try {
          state.printResult = await invoke("print_preview", { pdfFolder: null, jobs, merge: false, printer: name });
        } catch (error) {
          throw `${error}\n${t("queue.printStarted")}`;
        } finally { state.preview = null; state.pdfExported = false; state.working = false; }
      }); return;
    }
    case "reload-printers": loadPrinters(true); break;
    case "save": await saveSettings(); toast(t("admin.savedToast")); break;
    case "add-sku":
      dialog(t("dlg.addSku"), t("dlg.addSkuText"), [{ name: "code", label: t("sku.code") }], ({ code }) => {
        code = code.trim();
        if (!code || state.settings.skus.some((s) => s.code === code)) throw t("dlg.skuInvalid");
        state.settings.skus.push({ code, family: "", documents: [] });
        state.sku = state.settings.skus.length - 1; resetDocSelection(); markDirty();
      }); return;
    case "add-family":
      dialog(t("dlg.addFamily"), t("dlg.addFamilyText"), [{ name: "name", label: t("family.name") }], ({ name }) => {
        name = name.trim();
        if (!name || state.settings.families.some((f) => f.name === name)) throw t("dlg.familyInvalid");
        state.settings.families.push({ name, months: null, days: 0, excluded_dates: [], date_format: "yyyy/mm/dd", input_format: "yyyy/mm/dd", expiry_format: "" });
        state.family = state.settings.families.length - 1; markDirty();
      }); return;
    case "add-doc":
      dialog(t("dlg.addDoc"), t("dlg.addDocText"), [{ name: "number", label: "Document number" }, { name: "name", label: t("doc.name"), required: false }], ({ number, name: title }) => {
        number = number.trim();
        if (!number || selectedSku().documents.some((d) => d.number === number)) throw t("dlg.docInvalid");
        selectedSku().documents.push({ number, name: title.trim(), active_version: "", versions: [] });
        state.doc = selectedSku().documents.length - 1; state.version = 0; markDirty();
      }); return;
    case "add-version":
      dialog(t("dlg.addVersion"), t("dlg.addVersionText"), [{ name: "version", label: t("dlg.newVersion") }], ({ version }) => {
        version = version.trim();
        const doc = selectedDoc();
        if (!version || doc.versions.some((v) => v.version === version)) throw t("dlg.versionInvalid");
        const next = selectedVersion() ? structuredClone(selectedVersion()) : { template: "", check_version: false, version_sheet: "", version_cell: "", max_sublots: null, sheets: [], mappings: [], duplex: "" };
        next.version = version; doc.versions.push(next); state.version = doc.versions.length - 1; markDirty();
      }); return;
    case "clone-sku": {
      const sku = selectedSku();
      const fields = [
        { name: "code", label: t("clone.newSku") },
        { name: "family", label: "Family", options: [["", t("sku.chooseFamily")], ...state.settings.families.map((f) => [f.name, f.name])], value: sku.family, required: false },
        ...(sku.documents.length ? [{ type: "heading", label: t("clone.docsHeading") }] : []),
        ...sku.documents.map((d, i) => ({ name: `doc:${i}`, label: t("clone.docField", { number: d.number, name: d.name || "—" }), value: d.number, required: false })),
        ...(sku.documents.length ? [{ name: "scope", label: t("clone.versions"), options: [["active", t("clone.versionsActive")], ["all", t("clone.versionsAll")]], value: "active" }, ...pathFields()] : []),
      ];
      dialog(t("clone.skuTitle"), t("clone.skuText", { code: sku.code }), fields, (data) => {
        const code = data.code.trim();
        if (!code || state.settings.skus.some((s) => s.code === code)) throw t("dlg.skuInvalid");
        const options = pathOptions(data);
        const documents = [];
        sku.documents.forEach((d, i) => {
          const number = (data[`doc:${i}`] || "").trim();
          if (!number) return;
          if (documents.some((x) => x.number === number)) throw t("clone.duplicateDoc", { number });
          documents.push(cloneDocument(d, number, d.name, data.scope, 0, options));
        });
        state.settings.skus.push({ code, family: data.family || "", documents });
        state.sku = state.settings.skus.length - 1; resetDocSelection(); markDirty();
        const check = mismatchCount(documents);
        toast(`${t("clone.done", { count: documents.length })}${check ? t("clone.doneCheck", { count: check }) : ""}`, check > 0);
      }); return;
    }
    case "clone-doc": {
      const doc = selectedDoc();
      const fields = [
        { name: "sku", label: t("clone.targetSku"), options: state.settings.skus.map((s, i) => [String(i), s.code]), value: String(state.sku) },
        { name: "number", label: t("clone.newDoc"), value: doc.number },
        { name: "name", label: t("doc.name"), value: doc.name, required: false },
        { name: "scope", label: t("clone.versions"), options: [["selected", t("clone.versionsSelected")], ["active", t("clone.versionsActive")], ["all", t("clone.versionsAll")]], value: "selected" },
        ...pathFields(),
      ];
      const selectedIndex = state.version;
      dialog(t("clone.docTitle"), t("clone.docText", { number: doc.number }), fields, (data) => {
        const target = state.settings.skus[Number(data.sku)];
        const number = data.number.trim();
        if (!target || !number || target.documents.some((d) => d.number === number)) throw t("dlg.docInvalid");
        const copy = cloneDocument(doc, number, (data.name || "").trim(), data.scope, selectedIndex, pathOptions(data));
        target.documents.push(copy);
        state.sku = Number(data.sku); state.doc = target.documents.length - 1; state.version = 0; markDirty();
        const check = mismatchCount([copy]);
        toast(`${t("clone.done", { count: 1 })}${check ? t("clone.doneCheck", { count: check }) : ""}`, check > 0);
      }); return;
    }
    case "delete-sku":
      dialog(t("sku.delete"), t("dlg.deleteSkuText", { code: selectedSku().code }), [], () => {
        state.settings.skus.splice(state.sku, 1); state.sku = Math.max(0, state.sku - 1); resetDocSelection(); markDirty();
      }); return;
    case "delete-doc":
      dialog(t("doc.delete"), t("dlg.deleteDocText", { number: selectedDoc().number }), [], () => {
        const removed = selectedDoc().number;
        for (const set of selectedSku().print_sets || []) set.documents = set.documents.filter((n) => n !== removed);
        selectedSku().documents.splice(state.doc, 1); state.doc = Math.max(0, state.doc - 1); state.version = 0; markDirty();
      }); return;
    case "delete-version":
      if (selectedVersion().version === selectedDoc().active_version) throw t("dlg.activeVersion");
      dialog(t("dlg.deleteVersion"), t("dlg.deleteVersionText", { version: selectedVersion().version }), [], () => {
        selectedDoc().versions.splice(state.version, 1); state.version = Math.max(0, state.version - 1); markDirty();
      }); return;
    case "delete-family":
      if (state.settings.skus.some((s) => s.family === selectedFamily().name)) throw t("dlg.familyInUse");
      dialog(t("family.delete"), t("dlg.deleteFamilyText", { name: selectedFamily().name }), [], () => {
        state.settings.families.splice(state.family, 1); state.family = Math.max(0, state.family - 1); markDirty();
      }); return;
    case "pick-template": {
      const picked = await invoke("pick_template");
      if (picked) {
        const v = selectedVersion();
        v.template = picked.path;
        clearPageCounts(v);
        state.templateSheets[picked.path] = picked.sheets;
        const shown = visibleSheets(picked.sheets);
        if (!v.version_sheet && shown.length) v.version_sheet = shown[0];
        markDirty(); toast(t("version.sheetsRead", { count: shown.length }));
      }
      break;
    }
    case "reload-sheets": delete state.templateSheets[selectedVersion().template]; loadTemplateSheets(selectedVersion().template); break;
    case "add-sheet": {
      const v = selectedVersion();
      const used = new Set(v.sheets.map((sheet) => sheet.name));
      v.sheets.push({ name: templateSheets(v)?.find((name) => !used.has(name)) || "", sublot_index: null, sublot_last: null, page: null, page_count: null });
      state.focusAfterRender = `[data-scope="sheet"][data-index="${v.sheets.length - 1}"][data-field="name"]`;
      markDirty(); break;
    }
    case "add-all-sheets": {
      const v = selectedVersion();
      const used = new Set(v.sheets.map((sheet) => sheet.name));
      const added = (templateSheets(v) || []).filter((name) => !used.has(name));
      if (!added.length) { toast(t("sheets.allAdded")); break; }
      v.sheets = v.sheets.filter((sheet) => sheet.name).concat(added.map((name) => ({ name, sublot_index: null, sublot_last: null, page: null, page_count: null })));
      markDirty(); toast(t("sheets.added", { count: added.length })); break;
    }
    case "remove-sheet": selectedVersion().sheets.splice(indexOf(node), 1); markDirty(); break;
    case "page-setup": {
      const v = selectedVersion();
      const sheet = v.sheets[indexOf(node)];
      const page = sheet.page || emptyPage();
      const keep = t("page.keep");
      const others = v.sheets.filter((s) => s.name && s !== sheet);
      const fields = [
        { name: "print_area", label: t("page.area"), value: page.print_area, placeholder: "A1:L36", required: false },
        { name: "orientation", label: t("page.orientation"), options: [["", keep], ["portrait", t("page.portrait")], ["landscape", t("page.landscape")]], value: page.orientation, required: false },
        { name: "paper", label: t("page.paper"), options: [["", keep], ...papers], value: page.paper, required: false },
        { name: "fit", label: t("page.fit"), options: [["", keep], ["pages", t("page.fitPages")], ["scale", t("page.fitScale")]], value: page.fit, required: false },
        { name: "fit_wide", label: t("page.wide"), value: page.fit_wide ?? "", placeholder: "1", required: false },
        { name: "fit_tall", label: t("page.tall"), value: page.fit_tall ?? "", placeholder: t("page.auto"), required: false },
        { name: "scale", label: t("page.scale"), value: page.scale ?? "", placeholder: "100", required: false },
        { name: "row_breaks", label: t("page.rowBreaks"), value: page.row_breaks.join(", "), placeholder: "37, 73", required: false },
        { name: "col_breaks", label: t("page.colBreaks"), value: page.col_breaks.join(", "), placeholder: "M", required: false },
        { type: "checkbox", name: "reset", checked: false, label: t("page.reset") },
        ...(others.length ? [{ type: "heading", label: t("page.applyTo") }, ...others.map((s, i) => ({ type: "checkbox", name: `other:${i}`, checked: false, label: s.name }))] : []),
      ];
      dialog(t("page.title", { name: sheet.name }), t("page.text"), fields, (data) => {
        const next = data.reset ? null : parsePageSetup(data);
        sheet.page = next; sheet.page_count = null;
        let copied = 0;
        others.forEach((s, i) => { if (data[`other:${i}`]) { s.page = next ? structuredClone(next) : null; s.page_count = null; copied++; } });
        markDirty();
        toast(copied ? t("page.savedCopied", { count: copied }) : t("page.saved"));
      }); return;
    }
    case "edit-format": {
      const m = selectedVersion().mappings[indexOf(node)];
      dialog(t("fmt.title", { cell: `${m.sheet}!${m.cell}` }), t("fmt.text"), formatFields(m.format), (data) => {
        m.format = data.reset ? null : parseFormat(data);
        markDirty();
      }); return;
    }
    case "read-page-setup": {
      const v = selectedVersion();
      const names = v.sheets.map((s) => s.name).filter(Boolean);
      const mapped = v.mappings.filter((m) => m.sheet && m.cell);
      const fields = [
        { name: "source", label: t("page.readSource"), options: [...(v.template ? [["template", t("page.fromTemplate")]] : []), ["file", t("page.fromFile")]], value: v.template ? "template" : "file" },
        ...(mapped.length ? [{ type: "checkbox", name: "formats", checked: true, label: t("fmt.readToo", { count: mapped.length }) }] : []),
      ];
      dialog(t("page.readTitle"), t("page.readText"), fields, async (data) => {
        const cells = data.formats ? mapped.map((m) => ({ sheet: m.sheet, cell: m.cell.split(":")[0] })) : [];
        const result = await invoke("read_page_setup", { path: data.source === "template" ? v.template : null, sheets: names, cells });
        if (!result) return;
        for (const item of result.sheets) {
          const sheet = v.sheets.find((s) => s.name === item.sheet);
          if (sheet) { sheet.page = isEmptyPage(item.setup) ? null : item.setup; sheet.page_count = null; }
        }
        let formatted = 0;
        for (const m of mapped) {
          const found = (result.formats || []).find((f) => f.sheet === m.sheet && f.cell === m.cell.split(":")[0]);
          if (found) { m.format = found.format; formatted++; }
        }
        markDirty();
        const notes = [...result.warnings];
        if (result.missing.length) notes.push(t("page.readMissing", { names: result.missing.join(", ") }));
        const done = t("page.readDone", { count: result.sheets.length }) + (data.formats ? ` ${t("fmt.readDone", { count: formatted })}` : "");
        toast(`${done}${notes.length ? ` ${notes.join(" ")}` : ""}`, notes.length > 0);
      }); return;
    }
    case "read-page-counts": await readPageCounts(selectedVersion()); break;
    case "copy-mappings": {
      const v = selectedVersion();
      const counts = new Map();
      for (const m of v.mappings) if (m.sheet) counts.set(m.sheet, (counts.get(m.sheet) || 0) + 1);
      const sources = [...counts.entries()].sort((a, b) => b[1] - a[1]);
      const printSheets = v.sheets.filter((s) => s.name);
      const fields = [
        { name: "source", label: t("copy.source"), options: sources.map(([name, count]) => [name, t("copy.sourceOption", { name, count })]), value: sources[0]?.[0] },
        { type: "heading", label: t("copy.targets") },
        ...printSheets.map((s, i) => ({ type: "checkbox", name: `target:${i}`, checked: true, label: `${s.name} · ${s.sublot_index === null ? t("copy.unassigned") : t("copy.assigned", { n: sublotText(s) })}` })),
        { type: "checkbox", name: "auto", checked: true, label: t("copy.auto") },
      ];
      dialog(t("copy.title"), t("copy.text"), fields, (data) => {
        const targets = printSheets.filter((s, i) => data[`target:${i}`] && s.name !== data.source).map((s) => s.name);
        if (!targets.length) throw t("copy.noTarget");
        const result = copyMappings(v, data.source, targets, Boolean(data.auto));
        markDirty();
        toast(`${t("copy.done", { copied: result.copied, sheets: result.sheets })}${result.assigned ? t("copy.doneAssigned", { count: result.assigned }) : ""}.${result.warnings.length ? t("copy.doneWarnings", { warnings: result.warnings.join("; ") }) : ""}`, result.warnings.length > 0);
      }); return;
    }
    case "add-mapping": {
      const v = selectedVersion();
      const last = v.mappings[v.mappings.length - 1];
      v.mappings.push({ sheet: last?.sheet || templateSheets(v)?.[0] || "", cell: "", kind: "text", argument: "", sublot_index: null, default_value: "" });
      state.focusAfterRender = `[data-scope="mapping"][data-index="${v.mappings.length - 1}"][data-field="cell"]`;
      markDirty(); break;
    }
    case "remove-mapping": selectedVersion().mappings.splice(indexOf(node), 1); markDirty(); break;
    default: throw t("common.unsupported", { name });
  }
  render();
}

document.addEventListener("click", async (event) => {
  if (state.working) return;
  const nav = event.target.closest("[data-page]");
  if (nav) { navigate(nav.dataset.page); return; }
  const pop = $("#info-pop");
  if (pop && !pop.contains(event.target) && !event.target.closest('[data-action="info"]')) closeInfo();
  const node = event.target.closest("[data-action]");
  if (!node || node.disabled) return;
  try { await action(node.dataset.action, node); } catch (error) { toast(error, true); render(); }
});

document.addEventListener("input", (event) => {
  const node = event.target;
  if (node.id === "paste-input") {
    state.paste = node.value;
    if (state.batches.length) {
      state.batches = []; resetQueue();
      $("#batch-count").textContent = t("input.batchCount", { count: 0 });
      $("#batch-list").innerHTML = empty(t("input.changed"), t("input.changedText"));
      const next = document.querySelector('[data-action="go-queue"]');
      if (next) next.disabled = true;
    }
    return;
  }
  const { scope, field: key, index } = node.dataset;
  if (scope === "vfilter") {
    state.vfilter[node.dataset.kind][key] = node.value;
    const box = $("#version-table");
    if (box) { box.innerHTML = versionTableHtml(node.dataset.kind); fitLayout(); }
    return;
  }
  if (scope === "skufilter") {
    state.skuFilter = node.value;
    const box = $("#sku-items");
    if (box) { box.innerHTML = skuItems(); fitLists(box.parentElement); }
    return;
  }
  if (scope === "customfilter") {
    state.customFilter[key] = node.value;
    const box = $("#custom-items");
    if (box) { box.innerHTML = customItems(); fitLists(box.parentElement); }
    return;
  }
  if (scope === "solfilter") {
    state.solFilter[node.dataset.table] = node.value;
    const box = $(`#sol-table-${node.dataset.table}`);
    if (box) box.innerHTML = solRows(node.dataset.table);
    return;
  }
  if (scope === "trial") { state.trial[key] = node.value; return; }
  if (scope === "sol" || scope === "solset") {
    const data = state.settings.solutions;
    const row = scope === "sol" ? data[node.dataset.table][Number(index)] : data;
    if (!row) return;
    // Ô số để trống gửi null; backend báo lỗi khi lưu (riêng lượng nước trống là hợp lệ).
    const blank = key === "lot_line_position" ? 0 : null;
    row[key] = node.type !== "number" ? node.value : node.value === "" ? blank : Number(node.value);
    markDirty();
    return;
  }
  if (scope === "history") { state.history.text = node.value; return; }
  if (scope === "presetfilter") {
    state.presetFilter = node.value;
    const box = $("#preset-table");
    if (box) { box.innerHTML = presetTable(); fitLayout(); }
    return;
  }
  if (!scope || scope === "selection") return;
  // Khoảng sub-batch của sheet: chỉ nhận khi nhập xong (sự kiện change).
  if (scope === "sheet" && key === "sublots") return;
  if (scope === "packing") {
    const sku = selectedSku();
    if (!sku) return;
    (sku.packing ||= {})[key] = node.value === "" ? null : Number(node.value);
    markDirty();
    return;
  }
  const target = ({ sku: selectedSku(), doc: selectedDoc(), version: selectedVersion(), family: selectedFamily(), custom: state.settings.custom_values[state.custom], automation: state.settings.automation, step: state.settings.automation?.[node.dataset.script]?.steps[Number(index)], script: state.settings.automation?.[node.dataset.script], columns: ((script) => script && (script.columns ||= defaultColumns()))(state.settings.automation?.[node.dataset.script]), update: state.settings.automation && (state.settings.automation.update ||= { mode: "manual_all", times: [] }), sheet: selectedVersion()?.sheets[Number(index)], mapping: selectedVersion()?.mappings[Number(index)] })[scope];
  if (!target) return;
  // Đổi nguồn sang loại tham số khác (Custom, dung dịch, giá trị): giá trị cũ không còn ý nghĩa.
  if (scope === "mapping" && key === "kind" && argumentType(target.kind) !== argumentType(node.value)) target.argument = "";
  let value = node.type === "checkbox" ? node.checked : node.value;
  if (scope === "custom" && key === "expression") state.customCaret = [node.selectionStart, node.selectionEnd];
  if (key === "excluded_dates") value = value.split(/\r?\n/).map((d) => d.trim()).filter(Boolean);
  if (["months", "max_sublots"].includes(key)) value = value === "" ? null : Number(value);
  if (scope === "columns" && key === "states") value = value.split(/[,;]/).map((x) => x.trim()).filter(Boolean);
  if (scope === "update" && key === "times") value = value.split(/[,;\s]+/).map((x) => x.trim()).filter(Boolean);
  if (key === "days") value = value === "" ? null : Number(value);
  if (scope === "sheet" && key === "page_count") value = value === "" ? null : Number(value);
  if (scope === "sheet" && key === "name") target.page_count = null;
  if (scope === "doc" && key === "number") for (const set of selectedSku().print_sets || []) set.documents = set.documents.map((n) => n === target.number ? value : n);
  if (key === "sublot_index") value = value === "" ? null : Number(value) - 1;
  if (scope === "family" && key === "name") {
    const old = target.name;
    for (const sku of state.settings.skus) if (sku.family === old) sku.family = value;
  }
  if (scope === "version" && key === "version" && selectedDoc().active_version === target.version) selectedDoc().active_version = value;
  target[key] = value;
  if (scope === "family" && ["date_format", "expiry_format"].includes(key)) { updateDatePreview(value); showDatePreviews(); }
  markDirty();
});
document.addEventListener("change", (event) => {
  const node = event.target;
  if (node.dataset.scope === "selection" && node.dataset.field === "version") { state.version = Number(node.value); render(); }
  else if (node.dataset.scope === "sheet" && node.dataset.field === "sublots") {
    const sheet = selectedVersion()?.sheets[indexOf(node)];
    if (!sheet) return;
    try { Object.assign(sheet, parseSublots(node.value)); markDirty(); } catch (error) { toast(error, true); }
    node.value = sublotText(sheet);
  }
  else if (node.dataset.scope === "selection" && ["scope-doc", "scope-mixing", "scope-set"].includes(node.dataset.field)) {
    const batch = state.batches[indexOf(node)];
    const s = batchScope(batch.number);
    if (node.dataset.field === "scope-doc") { s.docs[node.dataset.doc] = node.checked; s.set = ""; }
    else if (node.dataset.field === "scope-mixing") { s.blank = !node.checked; s.set = ""; }
    else {
      s.set = node.value;
      const set = savedSku(batch.sku)?.print_sets?.find((x) => x.name === node.value);
      if (set) {
        setScopeDocs(batch, (number) => set.documents.includes(number));
        s.blank = set.require_mixing === false;
        const gone = set.documents.filter((n) => !savedSku(batch.sku).documents.some((d) => d.number === n));
        if (gone.length) toast(t("scope.setMissing", { documents: gone.join(", ") }), true);
      }
    }
    scopeChanged(); render();
  }
  else if (node.dataset.scope === "selection" && node.dataset.field === "print-job") {
    if (state.preview) {
      state.printSelection = state.preview.plan.jobs.map((_, i) => isJobSelected(i));
      state.printSelection[indexOf(node)] = node.checked;
    }
    render();
  }
  else if (node.dataset.scope === "selection" && node.dataset.field === "skip-revision-history") {
    state.skipRevisionHistory = node.checked;
    try { localStorage.setItem("dhr-skip-revision-history", String(node.checked)); } catch (error) { console.error("Không lưu được tuỳ chọn Revision History:", error); }
    render();
  }
  else if (node.dataset.scope === "selection" && node.dataset.field === "pdf-merge") {
    state.pdfMerge = node.checked;
    try { localStorage.setItem("dhr-pdf-merge", String(node.checked)); } catch (error) { console.error("Không lưu được tuỳ chọn gộp PDF:", error); }
    render();
  }
  else if (node.dataset.scope === "selection" && node.dataset.field === "pdf-printer") {
    state.pdfPrinter = node.value;
    try { localStorage.setItem("dhr-pdf-printer", state.pdfPrinter); } catch (error) { console.error("Không lưu được máy in sau PDF:", error); }
    render();
  }
  else if (node.dataset.scope === "selection" && node.dataset.field === "target") {
    state.target = node.value; state.preview = null; state.printResult = null;
    try { localStorage.setItem("dhr-target", state.target); } catch (error) { console.error("Không lưu được đích in:", error); }
    render();
  }
  else if (node.dataset.scope === "version" && node.dataset.field === "version") render();
  else if (node.dataset.scope === "step" && ["action", "element"].includes(node.dataset.field)) render();
  else if (node.dataset.scope === "update" && node.dataset.field === "mode") render();
  else if (node.dataset.scope === "history") loadHistory();
  else if (node.dataset.scope === "log") {
    state.log[node.dataset.field] = node.value.trim();
    if (node.dataset.field !== "user") state.log.preset = state.log.from || state.log.to ? "" : "24h";
    loadLog();
  }
  else if (node.dataset.scope === "selection" && node.dataset.field === "insert-token") {
    const custom = state.settings.custom_values[state.custom];
    const area = $("#custom-expression");
    if (custom && area && node.value) {
      const [start, end] = state.customCaret ?? [area.value.length, area.value.length];
      custom.expression = area.value.slice(0, start) + node.value + area.value.slice(end);
      const caret = start + node.value.length;
      state.customCaret = [caret, caret];
      markDirty(); render();
      const next = $("#custom-expression");
      next.focus(); next.setSelectionRange(caret, caret);
    }
  }
  else if (node.dataset.scope === "custom" && node.dataset.field === "name") {
    // Đổi tên khi rời ô: cập nhật ánh xạ và token {Tên} trong các giá trị khác.
    const before = node.dataset.original || "";
    const after = node.value.trim();
    const custom = state.settings.custom_values[state.custom];
    if (custom) custom.name = after;
    if (before && after && !sameName(before, after)) {
      for (const sku of state.settings.skus) for (const doc of sku.documents) for (const v of doc.versions) {
        for (const m of v.mappings) if (m.kind === "custom" && sameName(m.argument, before)) m.argument = after;
      }
      for (const other of state.settings.custom_values) {
        other.expression = other.expression.replace(/\{([^{}]+)\}/g, (match, token) => (sameName(token, before) ? `{${after}}` : match));
      }
    }
    markDirty(); render();
  }
  else if (node.dataset.scope === "custom" && node.dataset.field === "expression") {
    state.customCaret = [node.selectionStart, node.selectionEnd];
    render();
  }
  else if (node.dataset.scope === "mapping" && node.dataset.field === "argument" && node.tagName === "SELECT") {
    const m = selectedVersion()?.mappings[Number(node.dataset.index)];
    if (m && !needsSublot(m)) m.sublot_index = null;
    render();
  }
  else if (node.dataset.scope === "mapping" && node.dataset.field === "kind") {
    const m = selectedVersion()?.mappings[Number(node.dataset.index)];
    if (m) {
      if (!hasValue(m.kind)) m.argument = "";
      if (!needsSublot(m)) m.sublot_index = null;
    }
    render();
  }
});

// Ghi nhớ vị trí con trỏ trong biểu thức để chèn token khi chọn từ danh sách.
document.addEventListener("focusout", (event) => {
  if (event.target.id === "custom-expression") state.customCaret = [event.target.selectionStart, event.target.selectionEnd];
});

const themeButton = $("#theme-toggle");
function setTheme(theme) {
  document.documentElement.dataset.theme = theme;
  themeButton.innerHTML = theme === "dark" ? `☀ <span>${e(t("theme.light"))}</span>` : `☾ <span>${e(t("theme.dark"))}</span>`;
  try { localStorage.setItem("dhr-theme", theme); } catch (error) { console.error("Không lưu được giao diện:", error); }
}
themeButton.addEventListener("click", () => setTheme(document.documentElement.dataset.theme === "dark" ? "light" : "dark"));
try { document.documentElement.dataset.theme = localStorage.getItem("dhr-theme") === "dark" ? "dark" : "light"; } catch (error) { console.error("Không đọc được giao diện:", error); }

// Báo ngôn ngữ cho backend để thông báo lỗi dùng cùng ngôn ngữ với giao diện.
function syncBackendLanguage() {
  if (!invoke) return Promise.resolve();
  return invoke("set_language", { lang: language() }).catch((error) => console.error("Không đặt được ngôn ngữ backend:", error));
}
function setLang(lang) {
  setLanguage(lang);
  try { localStorage.setItem("dhr-lang", language()); } catch (error) { console.error("Không lưu được ngôn ngữ:", error); }
  syncBackendLanguage();
  // Các danh sách trạng thái chứa chuỗi đã dịch từ backend; đọc lại theo ngôn ngữ mới.
  state.templateSheets = Object.fromEntries(Object.entries(state.templateSheets).filter(([, value]) => Array.isArray(value)));
  if (state.printersError) { state.printers = null; state.printersError = ""; }
  applyStaticText();
  render();
}
document.addEventListener("keydown", (event) => { if (event.key === "Escape") closeInfo(); });
window.addEventListener("resize", () => { closeInfo(); fitLayout(); fitLists(); });
document.addEventListener("scroll", (event) => { if (!event.target.closest?.("#info-pop")) closeInfo(); }, true);
$("#lang-toggle").addEventListener("click", () => setLang(language() === "en" ? "vi" : "en"));
applyStaticText();
render();

async function loadSettings() {
  state.loading = true;
  render();
  try {
    if (!invoke) throw t("load.noTauri");
    await syncBackendLanguage();
    const saved = await invoke("load_settings");
    state.settings = saved.settings;
    state.persistedSettings = structuredClone(saved.settings);
    state.revision = saved.revision;
    state.ready = true;
    state.loadError = "";
    await refreshVersionStatus();
    setTimeout(() => autoUpdateTick(true));
  } catch (error) {
    state.ready = false;
    state.loadError = t("load.failed", { error });
  } finally {
    state.loading = false;
    render();
  }
}
loadSettings();
invoke?.("app_version").then((v) => { state.update.current = v; renderVersionBadge(); }).catch(() => {});
checkUpdate();
whatsNewOnStart().catch((error) => console.error("Có gì mới:", error));
setInterval(() => { autoUpdateTick().catch((error) => console.error("Tự động cập nhật:", error)); }, 30000);
