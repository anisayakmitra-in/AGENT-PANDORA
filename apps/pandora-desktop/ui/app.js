const invoke = window.__TAURI__?.core?.invoke;
const listen = window.__TAURI__?.event?.listen;
const tabOrder = ["chat", "explorer", "cockpit", "factory", "provider", "legal", "pulls", "scheduled", "plugins", "review", "history"];
const DOTS_BRIDGE_BASE = "http://127.0.0.1:47120";
window.__pandoraTaskMeta = window.__pandoraTaskMeta || {};

const FILE_PAGE_SIZE = 80;
const CHAT_DRAFT_KEY = "pandora-chat-draft";
let currentRelDir = "";
let selectedFileRel = "";
let lastSavedFileContent = "";
let fileDirty = false;
let lastExplorerEntries = [];
let explorerPageLimit = FILE_PAGE_SIZE;
let lastPanels = [];
let panelHealthFilter = "all";
let lastFocusedBeforePalette = null;
let lastFocusedBeforeDelete = null;
let lastFocusedBeforeRedirect = null;
let redirectTargetDotId = "";
let lastRenderedChatKey = "";
let lastPaletteMatches = [];
let termHistory = [];
let termHistoryIdx = -1;
let activeTabName = "chat";
const tabScrollTop = {};
const inFlightMap = new Map();
const activeAbortControllers = new Map();
const latencySamples = [];
const localErrorRing = [];

// Snapshot initial chat hero HTML so clearing/switching to empty sessions restores it.
const initialChatHeroHtml = document.querySelector("#chat-thread .chat-hero")?.outerHTML || "";

function debounce(fn, waitMs = 180) {
  let timer = null;
  return (...args) => {
    clearTimeout(timer);
    timer = setTimeout(() => fn(...args), waitMs);
  };
}

function deduped(key, fn) {
  if (inFlightMap.has(key)) return inFlightMap.get(key);
  const p = Promise.resolve()
    .then(fn)
    .finally(() => {
      inFlightMap.delete(key);
    });
  inFlightMap.set(key, p);
  return p;
}

async function fetchWithBackoff(url, opts = {}, retries = 2, cancelKey = null) {
  if (cancelKey && activeAbortControllers.has(cancelKey)) {
    try { activeAbortControllers.get(cancelKey).abort(); } catch (_) {}
  }
  const controller = typeof AbortController !== "undefined" ? new AbortController() : null;
  if (cancelKey && controller) activeAbortControllers.set(cancelKey, controller);
  const delays = [300, 600, 1200];
  let lastErr;
  try {
    for (let attempt = 0; attempt <= retries; attempt += 1) {
      try {
        const res = await fetch(url, { ...opts, signal: opts.signal || controller?.signal });
        if (res.status >= 500 && attempt < retries) {
          await new Promise((r) => setTimeout(r, delays[attempt] || 1200));
          continue;
        }
        return res;
      } catch (err) {
        if (err && err.name === "AbortError") throw err;
        lastErr = err;
        if (attempt >= retries) throw err;
        await new Promise((r) => setTimeout(r, delays[attempt] || 1200));
      }
    }
    throw lastErr || new Error("Request failed");
  } finally {
    if (cancelKey && activeAbortControllers.get(cancelKey) === controller) {
      activeAbortControllers.delete(cancelKey);
    }
  }
}

function recordLatencyMs(ms) {
  if (!Number.isFinite(ms) || ms < 0) return;
  latencySamples.push(ms);
  if (latencySamples.length > 100) latencySamples.shift();
  const pill = document.getElementById("desktop-p95-pill");
  if (!pill || !latencySamples.length) return;
  const sorted = latencySamples.slice().sort((a, b) => a - b);
  const idx = Math.min(sorted.length - 1, Math.floor(sorted.length * 0.95));
  pill.textContent = `p95 ${Math.round(sorted[idx])}ms`;
}

async function timedInvoke(cmd, args) {
  const t0 = performance.now();
  try {
    return await invoke(cmd, args);
  } finally {
    recordLatencyMs(performance.now() - t0);
  }
}

function renderLocalErrors() {
  const countEl = document.getElementById("local-error-count");
  const listEl = document.getElementById("local-error-list");
  if (countEl) countEl.textContent = String(localErrorRing.length);
  if (!listEl) return;
  listEl.innerHTML = "";
  if (!localErrorRing.length) {
    const empty = document.createElement("div");
    empty.className = "hint";
    empty.textContent = "No runtime errors captured in this session.";
    listEl.appendChild(empty);
    return;
  }
  localErrorRing.forEach((entry) => {
    const item = document.createElement("div");
    item.className = "local-err-item";
    const strong = document.createElement("strong");
    strong.textContent = `[${entry.time}] ${entry.source}`;
    item.appendChild(strong);
    item.appendChild(document.createTextNode(entry.message));
    listEl.appendChild(item);
  });
}

function recordLocalError(source, err) {
  const message = err instanceof Error ? err.message : String(err || "Unknown error");
  const time = new Intl.DateTimeFormat(undefined, {
    hour: "2-digit",
    minute: "2-digit",
    second: "2-digit",
  }).format(new Date());
  localErrorRing.unshift({ time, source, message });
  if (localErrorRing.length > 30) localErrorRing.pop();
  renderLocalErrors();
}

function withRenderBoundary(containerEl, label, renderFn, retryFn) {
  if (!containerEl) return;
  try {
    renderFn();
  } catch (err) {
    recordLocalError(label, err);
    containerEl.innerHTML = "";
    const card = document.createElement("div");
    card.className = "error-boundary-card";
    const msg = document.createElement("span");
    msg.className = "error-boundary-msg";
    msg.textContent = `${label} failed to render: ${err?.message || err}`;
    card.appendChild(msg);
    if (typeof retryFn === "function") {
      const btn = document.createElement("button");
      btn.type = "button";
      btn.className = "m3-btn m3-btn-outlined m3-btn-xs";
      btn.textContent = "Retry";
      btn.addEventListener("click", retryFn);
      card.appendChild(btn);
    }
    containerEl.appendChild(card);
  }
}

function setFieldError(inputEl, errId, message) {
  if (inputEl) inputEl.classList.add("input-invalid");
  const errEl = document.getElementById(errId);
  if (errEl) errEl.textContent = message;
}

function clearFieldError(inputEl, errId) {
  if (inputEl) inputEl.classList.remove("input-invalid");
  const errEl = document.getElementById(errId);
  if (errEl) errEl.textContent = "";
}

function showToast(message, optsOrIsError = false) {
  const region = document.getElementById("toast-region");
  if (!region) return;
  const opts = typeof optsOrIsError === "boolean"
    ? { isError: optsOrIsError }
    : (optsOrIsError || {});
  const el = document.createElement("div");
  el.className = `toast${opts.isError ? " error" : ""}`;
  const text = document.createElement("span");
  text.textContent = message;
  el.appendChild(text);

  let dismissed = false;
  const dismiss = () => {
    if (dismissed) return;
    dismissed = true;
    const removeNow = () => el.remove();
    el.addEventListener("transitionend", removeNow, { once: true });
    el.classList.add("leaving");
    setTimeout(removeNow, 240);
  };

  if (opts.actionLabel && typeof opts.onAction === "function") {
    const actionBtn = document.createElement("button");
    actionBtn.type = "button";
    actionBtn.className = "toast-action-btn";
    actionBtn.textContent = opts.actionLabel;
    actionBtn.addEventListener("click", () => {
      dismiss();
      opts.onAction();
    });
    el.appendChild(actionBtn);
  }

  region.appendChild(el);
  setTimeout(dismiss, opts.durationMs || (opts.actionLabel ? 5000 : 2600));
}

function getCanonicalHash(name) {
  const map = {
    chat: "chat",
    explorer: "explore",
    cockpit: "activity",
    factory: "tasks",
    review: "review",
    history: "history",
    provider: "settings",
    pulls: "pulls",
    scheduled: "scheduled",
    plugins: "plugins",
  };
  return `#/${map[name] || "chat"}`;
}

function selectTab(rawName, updateHash = true) {
  const aliasKey = String(rawName || "").toLowerCase();
  let name = (typeof TAB_ALIASES !== "undefined" && TAB_ALIASES[aliasKey]) || aliasKey;
  if (name === "legal") {
    name = "provider";
    window.__pandoraPendingSettingsSection = "privacy";
  } else if (aliasKey === "controls") {
    name = "provider";
    window.__pandoraPendingSettingsSection = "controls";
  }
  if (!tabOrder.includes(name)) name = "chat";
  const mainEl = document.getElementById("main-content");
  const chatThread = document.getElementById("chat-thread");
  if (activeTabName) {
    tabScrollTop[activeTabName] = activeTabName === "chat" && chatThread
      ? chatThread.scrollTop
      : (mainEl?.scrollTop || 0);
  }
  activeTabName = name;

  document.querySelectorAll(".m3-nav-item[data-tab]").forEach((b) => {
    const active = b.dataset.tab === name;
    b.classList.toggle("active", active);
    b.setAttribute("aria-selected", active ? "true" : "false");
  });
  document.querySelectorAll(".tab").forEach((s) => {
    const active = s.id === `tab-${name}`;
    s.classList.toggle("active", active);
    s.hidden = !active;
  });

  if (updateHash) {
    try {
      const targetHash = getCanonicalHash(name);
      if (location.hash !== targetHash) history.replaceState(null, "", targetHash);
    } catch (_) {}
  }

  requestAnimationFrame(() => {
    const saved = tabScrollTop[name] || 0;
    if (name === "chat" && chatThread && saved > 0) chatThread.scrollTop = saved;
    else if (mainEl) mainEl.scrollTop = saved;
  });

  if (name === "cockpit" || name === "plugins") {
    refreshDesktopDotsAndPlugins();
  } else if (name === "review" || name === "pulls") {
    refreshGitDiff();
    refreshPatchTx();
  } else if (name === "history") {
    refreshPatchTx();
    refreshHarnessesAndHandoffs();
  }

  window.dispatchEvent(new CustomEvent("pandora:tabchange", { detail: { name, rawName: aliasKey } }));
}
window.__pandoraSelectTab = selectTab;

const navButtons = Array.from(document.querySelectorAll(".m3-nav-item[data-tab]"));
navButtons.forEach((btn, idx) => {
  btn.addEventListener("click", () => selectTab(btn.dataset.tab));
  btn.addEventListener("keydown", (e) => {
    if (e.key === "ArrowDown") {
      e.preventDefault();
      const next = navButtons[(idx + 1) % navButtons.length];
      next.focus();
      selectTab(next.dataset.tab);
    } else if (e.key === "ArrowUp") {
      e.preventDefault();
      const prev = navButtons[(idx - 1 + navButtons.length) % navButtons.length];
      prev.focus();
      selectTab(prev.dataset.tab);
    }
  });
});

// Collapsible sidebar (persisted)
function applySidebarCollapsed(collapsed) {
  const shell = document.getElementById("app-shell");
  if (!shell) return;
  shell.classList.toggle("collapsed", collapsed);
  localStorage.setItem("pandora-sidebar-collapsed", collapsed ? "1" : "0");
}
if (localStorage.getItem("pandora-sidebar-collapsed") === "1") {
  applySidebarCollapsed(true);
}
document.getElementById("sidebar-toggle-btn")?.addEventListener("click", () => {
  const shell = document.getElementById("app-shell");
  applySidebarCollapsed(!shell?.classList.contains("collapsed"));
});

document.addEventListener("keydown", (e) => {
  if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "k") {
    e.preventDefault();
    openCommandPalette();
  } else if ((e.ctrlKey || e.metaKey) && e.key === ",") {
    e.preventDefault();
    selectTab("provider");
  } else if (e.altKey && e.key >= "1" && e.key <= "6") {
    e.preventDefault();
    const target = tabOrder[Number(e.key) - 1];
    if (target) selectTab(target);
  }
});

// Safe inline markdown rendering: **bold** and `code` via DOM nodes only.
function appendInlineMarkdown(parent, line) {
  const regex = /(\*\*[^*]+\*\*|`[^`]+`)/g;
  let last = 0;
  let m;
  while ((m = regex.exec(line)) !== null) {
    if (m.index > last) {
      parent.appendChild(document.createTextNode(line.slice(last, m.index)));
    }
    const tok = m[0];
    if (tok.startsWith("**") && tok.endsWith("**")) {
      const strong = document.createElement("strong");
      strong.textContent = tok.slice(2, -2);
      parent.appendChild(strong);
    } else if (tok.startsWith("`") && tok.endsWith("`")) {
      const code = document.createElement("code");
      code.className = "md-inline-code";
      code.textContent = tok.slice(1, -1);
      parent.appendChild(code);
    }
    last = regex.lastIndex;
  }
  if (last < line.length) {
    parent.appendChild(document.createTextNode(line.slice(last)));
  }
}

function appendProseBlock(container, prose) {
  const lines = prose.split("\n");
  let listEl = null;
  const flushList = () => {
    if (listEl) {
      container.appendChild(listEl);
      listEl = null;
    }
  };
  lines.forEach((raw) => {
    const trimmed = raw.trim();
    if (!trimmed) {
      flushList();
      return;
    }
    const headingMatch = trimmed.match(/^(#{1,3})\s+(.*)$/);
    if (headingMatch) {
      flushList();
      const h = document.createElement("div");
      h.className = "md-heading";
      appendInlineMarkdown(h, headingMatch[2]);
      container.appendChild(h);
      return;
    }
    const bulletMatch = trimmed.match(/^[-*]\s+(.*)$/);
    if (bulletMatch) {
      if (!listEl) {
        listEl = document.createElement("ul");
        listEl.className = "md-list";
      }
      const li = document.createElement("li");
      appendInlineMarkdown(li, bulletMatch[1]);
      listEl.appendChild(li);
      return;
    }
    flushList();
    const p = document.createElement("p");
    appendInlineMarkdown(p, trimmed);
    container.appendChild(p);
  });
  flushList();
}

function renderSafeContent(container, text) {
  const parts = String(text).split(/```([a-zA-Z0-9_-]*)\n?([\s\S]*?)```/g);
  for (let i = 0; i < parts.length; i += 3) {
    const prose = parts[i];
    if (prose && prose.trim()) {
      appendProseBlock(container, prose);
    }
    if (i + 2 < parts.length) {
      const lang = parts[i + 1] || "code";
      const code = parts[i + 2] || "";
      const card = document.createElement("div");
      card.className = "code-card";
      const head = document.createElement("div");
      head.className = "code-card-head";
      const lbl = document.createElement("span");
      lbl.textContent = lang;
      const copyBtn = document.createElement("button");
      copyBtn.className = "code-copy-btn";
      copyBtn.type = "button";
      copyBtn.textContent = "Copy";
      copyBtn.addEventListener("click", () => {
        navigator.clipboard?.writeText(code);
        copyBtn.textContent = "Copied";
        setTimeout(() => { copyBtn.textContent = "Copy"; }, 1200);
      });
      head.appendChild(lbl);
      head.appendChild(copyBtn);
      const pre = document.createElement("pre");
      pre.textContent = code.trimEnd();
      card.appendChild(head);
      card.appendChild(pre);
      container.appendChild(card);
    }
  }
}

function bindHeroPromptChips() {
  document.querySelectorAll("#chat-thread .prompt-chip").forEach((chip) => {
    chip.addEventListener("click", () => {
      const input = document.getElementById("chat-input");
      input.value = chip.dataset.prompt || "";
      autoResizeComposer();
      sendChat();
    });
  });
}

function restoreChatHero() {
  const thread = document.getElementById("chat-thread");
  if (!thread || !initialChatHeroHtml) return;
  thread.innerHTML = initialChatHeroHtml;
  bindHeroPromptChips();
}

function makeSvgIcon(pathD, extraClass) {
  const svg = document.createElementNS("http://www.w3.org/2000/svg", "svg");
  svg.setAttribute("viewBox", "0 0 24 24");
  svg.setAttribute("aria-hidden", "true");
  svg.setAttribute("class", `m3-icon-sm ${extraClass}`);
  const p = document.createElementNS("http://www.w3.org/2000/svg", "path");
  p.setAttribute("d", pathD);
  svg.appendChild(p);
  return svg;
}

function formatBytes(bytes) {
  if (!bytes) return "";
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
}

function detectLanguage(path) {
  const ext = (path.split(".").pop() || "").toLowerCase();
  const map = {
    rs: "Rust", js: "JavaScript", ts: "TypeScript", py: "Python",
    dart: "Dart", json: "JSON", toml: "TOML", yaml: "YAML", yml: "YAML",
    md: "Markdown", html: "HTML", css: "CSS", sh: "Shell", sql: "SQL",
  };
  return map[ext] || (ext ? ext.toUpperCase() : "Text");
}

function updateEditorStatusBar() {
  const bar = document.getElementById("editor-status-bar");
  const dirtyEl = document.getElementById("editor-dirty-pill");
  if (!bar) return;
  const infoSpan = bar.querySelector("span");
  if (!selectedFileRel) {
    if (infoSpan) infoSpan.textContent = "No file selected";
    if (dirtyEl) {
      dirtyEl.textContent = "Idle";
      dirtyEl.className = "dirty-pill";
    }
    return;
  }
  const content = document.getElementById("file-preview")?.value || "";
  const lines = content.split("\n").length;
  const bytes = new Blob([content]).size;
  if (infoSpan) {
    infoSpan.textContent = `${detectLanguage(selectedFileRel)} • ${lines} lines • ${formatBytes(bytes) || "0 B"}`;
  }
  if (dirtyEl) {
    dirtyEl.textContent = fileDirty ? "Unsaved" : "Saved";
    dirtyEl.className = `dirty-pill${fileDirty ? " unsaved" : ""}`;
  }
}

function renderPanelsGrid() {
  const grid = document.getElementById("panels-grid");
  if (!grid) return;
  withRenderBoundary(grid, "Telemetry Panels", () => {
    const q = (document.getElementById("panel-search-input")?.value || "").trim().toLowerCase();
    const filtered = (lastPanels || []).filter((p) => {
      const health = String(p.health || "healthy").toLowerCase();
      if (panelHealthFilter === "healthy" && health !== "healthy") return false;
      if (panelHealthFilter === "attention" && health === "healthy") return false;
      if (!q) return true;
      return String(p.title || "").toLowerCase().includes(q)
        || String(p.kind || "").toLowerCase().includes(q)
        || String(p.headline || "").toLowerCase().includes(q);
    });

    grid.innerHTML = "";
    if (!filtered.length) {
      const empty = document.createElement("div");
      empty.className = "hint";
      empty.textContent = "No telemetry panels match the current filter.";
      grid.appendChild(empty);
      return;
    }

    filtered.forEach((p) => {
      const card = document.createElement("div");
      card.className = "m3-card";
      const head = document.createElement("div");
      head.className = "panel-card-head";
      const h3 = document.createElement("h3");
      h3.textContent = p.title || p.kind || "Panel";
      const healthRaw = String(p.health || "healthy");
      const isHealthy = healthRaw.toLowerCase() === "healthy";
      const badge = document.createElement("span");
      badge.className = `m3-chip${isHealthy ? "" : " warn"}`;
      badge.textContent = healthRaw.toUpperCase();
      head.appendChild(h3);
      head.appendChild(badge);
      card.appendChild(head);

      if (p.headline) {
        const hl = document.createElement("div");
        hl.className = "panel-headline";
        hl.textContent = p.headline;
        card.appendChild(hl);
      }

      if (p.metrics && typeof p.metrics === "object") {
        const entries = Object.entries(p.metrics);
        if (entries.length) {
          const metricsBox = document.createElement("div");
          metricsBox.className = "panel-metrics";
          entries.slice(0, 5).forEach(([k, v]) => {
            const row = document.createElement("div");
            row.className = "panel-metric-row";
            const ks = document.createElement("span");
            ks.textContent = k;
            const vs = document.createElement("span");
            vs.textContent = String(v);
            row.appendChild(ks);
            row.appendChild(vs);
            metricsBox.appendChild(row);
          });
          card.appendChild(metricsBox);
        }
      }
      grid.appendChild(card);
    });
  }, renderPanelsGrid);
}

function renderState(state) {
  const wsEl = document.getElementById("ws-path-input");
  if (wsEl) wsEl.value = state.workspace_root || "";
  const provPill = document.getElementById("active-provider-pill");
  if (provPill && state.provider) {
    const provText = `${state.provider.protocol} ${state.provider.model_id}`;
    provPill.textContent = provText;
    const rtLine = document.getElementById("sb-runtime-line");
    if (rtLine) rtLine.title = `Local Runtime Active - ${provText}`;
  }
  const modelLabel = document.getElementById("model-label");
  const modelOpt = document.getElementById("model-option");
  if (state.provider?.model_id) {
    if (modelLabel) modelLabel.textContent = state.provider.model_id;
    if (modelOpt) modelOpt.textContent = state.provider.model_id;
  }

  const snap = state.cockpit || {};
  const mPanels = document.getElementById("m-panels");
  const mHealthy = document.getElementById("m-healthy");
  const mJepa = document.getElementById("m-jepa");
  const mVicreg = document.getElementById("m-vicreg");
  if (mPanels) mPanels.textContent = snap.panel_count ?? "—";
  if (mHealthy) mHealthy.textContent = snap.healthy_panels ?? "—";
  if (mJepa) mJepa.textContent = snap.jepa_surprise != null ? Number(snap.jepa_surprise).toFixed(3) : "0.000";
  if (mVicreg) mVicreg.textContent = snap.jepa_vicreg_loss != null ? Number(snap.jepa_vicreg_loss).toFixed(4) : "0.0000";

  lastPanels = Array.isArray(snap.panels) ? snap.panels : [];
  renderPanelsGrid();

  if (state.feature_flags) {
    const fj = document.getElementById("flag-jepa");
    const fc = document.getElementById("flag-check");
    const fr = document.getElementById("flag-review");
    if (fj) fj.checked = !!state.feature_flags.jepa_surprise_gating;
    if (fc) fc.checked = !!state.feature_flags.automated_check_brake;
    if (fr) fr.checked = !!state.feature_flags.cold_diff_review_brake;
  }

  const runsEl = document.getElementById("factory-runs-list");
  if (runsEl && state.factory_runs) {
    runsEl.innerHTML = "";
    state.factory_runs.slice().reverse().slice(0, 8).forEach((r) => {
      const row = document.createElement("div");
      row.className = "run-item";
      const summary = document.createElement("span");
      summary.className = "run-summary";
      summary.textContent = `#${r.run_id} [${r.task_kind}] ${r.summary}`;
      const pill = document.createElement("span");
      const st = String(r.status || "done").toLowerCase();
      pill.className = `status-pill ${st === "passed" ? "passed" : st === "failed" ? "failed" : ""}`;
      pill.textContent = st;
      row.appendChild(summary);
      row.appendChild(pill);
      runsEl.appendChild(row);
    });
  }

  const sessSel = document.getElementById("session-select");
  if (sessSel && Array.isArray(state.session_ids)) {
    sessSel.innerHTML = "";
    state.session_ids.forEach((id) => {
      const opt = document.createElement("option");
      opt.value = id;
      opt.textContent = id;
      if (id === state.active_session) opt.selected = true;
      sessSel.appendChild(opt);
    });
  }

  const thread = document.getElementById("chat-thread");
  const history = state.chat_history || [];
  const lastTurn = history[history.length - 1];
  const chatKey = `${state.active_session || "default"}:${history.length}:${lastTurn ? `${lastTurn.role}:${lastTurn.turns}:${lastTurn.tool_calls}:${(lastTurn.content || "").length}` : ""}`;
  if (thread && history.length > 0 && chatKey !== lastRenderedChatKey) {
    lastRenderedChatKey = chatKey;
    thread.innerHTML = "";
    history.forEach((turn) => {
      if (turn.role === "user") {
        window.__pandoraLastUserPrompt = turn.content || window.__pandoraLastUserPrompt || "";
      }
      const box = document.createElement("div");
      box.className = `chat-msg ${turn.role === "user" ? "user" : "assistant"}`;
      if (turn.role !== "user") {
        const meta = document.createElement("div");
        meta.className = "chat-meta";
        const tools = turn.tools_used?.length ? ` • tools: ${turn.tools_used.join(", ")}` : "";
        const info = document.createElement("span");
        info.textContent = `Pandora • ${turn.turns || 1} turns • ${turn.tool_calls || 0} tool calls${tools}`;
        const copyBtn = document.createElement("button");
        copyBtn.type = "button";
        copyBtn.className = "msg-copy-btn";
        copyBtn.textContent = "Copy";
        copyBtn.addEventListener("click", () => {
          navigator.clipboard?.writeText(turn.content || "");
          copyBtn.textContent = "Copied";
          setTimeout(() => { copyBtn.textContent = "Copy"; }, 1200);
        });
        meta.appendChild(info);
        meta.appendChild(copyBtn);
        box.appendChild(meta);

        if ((turn.turns || 0) > 0 || (turn.tool_calls || 0) > 0 || turn.tools_used?.length) {
          const steps = document.createElement("details");
          steps.className = "chat-steps";
          const sum = document.createElement("summary");
          const toolCount = turn.tool_calls || (turn.tools_used || []).length;
          sum.textContent = `Steps (${turn.turns || 1} turn${(turn.turns || 1) === 1 ? "" : "s"}, ${toolCount} tool call${toolCount === 1 ? "" : "s"})`;
          const sBody = document.createElement("div");
          sBody.className = "chat-steps-body";
          sBody.textContent = turn.tools_used?.length
            ? `Tools used: ${turn.tools_used.join(", ")}`
            : "Completed locally without external tool calls.";
          steps.appendChild(sum);
          steps.appendChild(sBody);
          box.appendChild(steps);
        }
      }
      const body = document.createElement("div");
      body.className = "chat-body";
      renderSafeContent(body, turn.content);
      box.appendChild(body);
      thread.appendChild(box);
    });
    thread.scrollTop = thread.scrollHeight;
  } else if (thread && history.length === 0 && lastRenderedChatKey !== "") {
    lastRenderedChatKey = "";
    restoreChatHero();
  }

  window.__pandoraLastState = state;
  window.dispatchEvent(new CustomEvent("pandora:state", { detail: state }));
}

async function loadState() {
  if (!invoke) return;
  return deduped("app-state", async () => {
    const st = await timedInvoke("get_app_state");
    renderState(st);
    await loadExplorer(currentRelDir);
    refreshDesktopDotsAndPlugins();
    refreshGitDiff();
    refreshPatchTx();
  });
}

function renderBreadcrumbs(relPath) {
  const bar = document.getElementById("explorer-breadcrumbs");
  if (!bar) return;
  bar.innerHTML = "";
  const parts = String(relPath || "").split("/").filter(Boolean);
  const rootBtn = document.createElement("button");
  rootBtn.type = "button";
  rootBtn.className = `breadcrumb-btn${parts.length === 0 ? " current" : ""}`;
  rootBtn.textContent = "/";
  rootBtn.addEventListener("click", () => loadExplorer(""));
  bar.appendChild(rootBtn);
  let acc = "";
  parts.forEach((seg, idx) => {
    const sep = document.createElement("span");
    sep.className = "breadcrumb-sep";
    sep.textContent = "/";
    bar.appendChild(sep);
    acc = acc ? `${acc}/${seg}` : seg;
    const target = acc;
    const btn = document.createElement("button");
    btn.type = "button";
    btn.className = `breadcrumb-btn${idx === parts.length - 1 ? " current" : ""}`;
    btn.textContent = seg;
    btn.addEventListener("click", () => loadExplorer(target));
    bar.appendChild(btn);
  });
}

function renderExplorerList(entries) {
  const listEl = document.getElementById("file-list");
  if (!listEl) return;
  withRenderBoundary(listEl, "Workspace Explorer", () => {
    const filter = (document.getElementById("explorer-filter")?.value || "").trim().toLowerCase();
    listEl.innerHTML = "";
    const visible = filter
      ? (entries || []).filter((entry) => entry.name.toLowerCase().includes(filter))
      : (entries || []);

    if (visible.length === 0) {
      const empty = document.createElement("div");
      empty.className = "hint";
      empty.textContent = "No matching files.";
      listEl.appendChild(empty);
      return;
    }

    const page = visible.slice(0, explorerPageLimit);
    page.forEach((entry) => {
      const btn = document.createElement("button");
      btn.className = `file-row${entry.rel_path === selectedFileRel ? " selected" : ""}`;
      btn.type = "button";
      const icon = entry.is_dir
        ? makeSvgIcon("M10 4H4c-1.1 0-1.99.9-1.99 2L2 18c0 1.1.9 2 2 2h16c1.1 0 2-.9 2-2V8c0-1.1-.9-2-2-2h-8l-2-2z", "ico-dir")
        : makeSvgIcon("M14 2H6c-1.1 0-1.99.9-1.99 2L4 20c0 1.1.89 2 1.99 2H18c1.1 0 2-.9 2-2V8l-6-6zm2 16H8v-2h8v2zm0-4H8v-2h8v2zm-3-5V3.5L18.5 9H13z", "ico-file");
      const nameSpan = document.createElement("span");
      nameSpan.className = "file-name";
      nameSpan.textContent = entry.name;
      btn.appendChild(icon);
      btn.appendChild(nameSpan);
      if (!entry.is_dir) {
        const sizeSpan = document.createElement("span");
        sizeSpan.className = "file-size";
        sizeSpan.textContent = formatBytes(entry.size_bytes);
        btn.appendChild(sizeSpan);
      }
      btn.addEventListener("click", async () => {
        if (entry.is_dir) {
          await loadExplorer(entry.rel_path);
        } else {
          selectedFileRel = entry.rel_path;
          fileDirty = false;
          document.querySelectorAll(".file-row").forEach((r) => r.classList.remove("selected"));
          btn.classList.add("selected");
          document.getElementById("preview-filename").textContent = entry.rel_path;
          document.getElementById("ask-file-btn").disabled = false;
          document.getElementById("save-file-btn").disabled = false;
          const content = await timedInvoke("read_workspace_file", { relPath: entry.rel_path });
          lastSavedFileContent = content;
          document.getElementById("file-preview").value = content;
          updateEditorStatusBar();
        }
      });
      listEl.appendChild(btn);
    });

    if (visible.length > explorerPageLimit) {
      const moreBtn = document.createElement("button");
      moreBtn.type = "button";
      moreBtn.className = "load-more-btn";
      moreBtn.textContent = `Load more (${visible.length - explorerPageLimit} remaining)`;
      moreBtn.addEventListener("click", () => {
        explorerPageLimit += FILE_PAGE_SIZE;
        renderExplorerList(lastExplorerEntries);
      });
      listEl.appendChild(moreBtn);
    }
  }, () => loadExplorer(currentRelDir));
}

async function loadExplorer(relPath) {
  if (!invoke) return;
  currentRelDir = relPath;
  explorerPageLimit = FILE_PAGE_SIZE;
  renderBreadcrumbs(relPath);
  const listEl = document.getElementById("file-list");
  try {
    lastExplorerEntries = await timedInvoke("list_workspace_entries", { relPath });
    renderExplorerList(lastExplorerEntries);
  } catch (err) {
    listEl.textContent = String(err);
  }
}

function autoResizeComposer() {
  const input = document.getElementById("chat-input");
  if (!input) return;
  input.style.height = "auto";
  input.style.height = `${Math.min(180, Math.max(44, input.scrollHeight))}px`;
}

async function sendChat() {
  if (!invoke) return;
  const input = document.getElementById("chat-input");
  const prompt = input.value.trim();
  if (!prompt) return;
  window.__pandoraLastUserPrompt = prompt;
  const btn = document.getElementById("send-chat-btn");
  btn.disabled = true;
  input.value = "";
  autoResizeComposer();
  const statusLine = document.getElementById("chat-status-line");
  statusLine.textContent = "Thinking locally…";
  const thread = document.getElementById("chat-thread");
  const hero = thread.querySelector(".chat-hero");
  if (hero) hero.remove();
  const skel = document.createElement("div");
  skel.className = "skeleton-msg";
  skel.innerHTML = '<div class="skeleton-line"></div><div class="skeleton-line short"></div>';
  thread.appendChild(skel);
  thread.scrollTop = thread.scrollHeight;
  try {
    const nextState = await timedInvoke("send_chat_message", { prompt });
    try { localStorage.removeItem(CHAT_DRAFT_KEY); } catch (_) {}
    const latestTurn = (nextState?.chat_history || []).slice(-1)[0];
    if (latestTurn && latestTurn.role !== "user" && ((latestTurn.tool_calls || 0) > 0 || (latestTurn.tools_used || []).length > 0)) {
      window.__pandoraActiveThreadEdited = true;
    }
    renderState(nextState);
    statusLine.textContent = "Zero telemetry • Local-first execution";
    refreshGitDiff();
    refreshPatchTx();
  } catch (err) {
    skel.remove();
    input.value = prompt;
    autoResizeComposer();
    input.focus();
    statusLine.textContent = `Error: ${err}`;
  } finally {
    btn.disabled = false;
  }
}

bindHeroPromptChips();
document.getElementById("send-chat-btn").addEventListener("click", sendChat);
document.getElementById("chat-input").addEventListener("input", (e) => {
  autoResizeComposer();
  try {
    if (e.target.value) localStorage.setItem(CHAT_DRAFT_KEY, e.target.value);
    else localStorage.removeItem(CHAT_DRAFT_KEY);
  } catch (_) {}
});
document.getElementById("chat-input").addEventListener("keydown", (e) => {
  if (e.key === "Enter" && !e.shiftKey) {
    e.preventDefault();
    sendChat();
  }
});

document.getElementById("clear-chat-btn").addEventListener("click", async () => {
  window.__pandoraActiveThreadEdited = false;
  const input = document.getElementById("chat-input");
  if (input) { input.value = ""; autoResizeComposer(); }
  try { localStorage.removeItem(CHAT_DRAFT_KEY); } catch (_) {}
  if (!invoke) return;
  await invoke("clear_chat_history");
  const st = await invoke("get_app_state");
  renderState(st);
});

document.getElementById("session-select")?.addEventListener("change", async (e) => {
  window.__pandoraActiveThreadEdited = false;
  if (!invoke) return;
  const st = await invoke("select_session", { sessionId: e.target.value });
  renderState(st);
  showToast(`Session: ${e.target.value}`);
});

document.getElementById("new-session-btn")?.addEventListener("click", async () => {
  window.__pandoraActiveThreadEdited = false;
  const input = document.getElementById("chat-input");
  if (input) { input.value = ""; autoResizeComposer(); }
  try { localStorage.removeItem(CHAT_DRAFT_KEY); } catch (_) {}
  if (!invoke) return;
  const id = `session-${Date.now().toString().slice(-4)}`;
  const st = await invoke("select_session", { sessionId: id });
  renderState(st);
  showToast(`Created session: ${id}`);
});

async function applyWorkspaceRoot() {
  if (!invoke) return;
  const path = document.getElementById("ws-path-input").value.trim();
  if (!path) return;
  try {
    await invoke("set_workspace_root", { path });
    currentRelDir = "";
    selectedFileRel = "";
    fileDirty = false;
    updateEditorStatusBar();
    await loadState();
    showToast("Workspace updated");
  } catch (err) {
    document.getElementById("chat-status-line").textContent = `Workspace error: ${err}`;
    showToast(`Workspace error: ${err}`, true);
  }
}
document.getElementById("ws-set-btn").addEventListener("click", applyWorkspaceRoot);
document.getElementById("ws-path-input").addEventListener("keydown", (e) => {
  if (e.key === "Enter") {
    e.preventDefault();
    applyWorkspaceRoot();
  }
});

document.getElementById("explorer-up-btn").addEventListener("click", async () => {
  const parts = currentRelDir.split("/").filter(Boolean);
  parts.pop();
  await loadExplorer(parts.join("/"));
});

document.getElementById("ask-file-btn").addEventListener("click", () => {
  if (!selectedFileRel) return;
  selectTab("chat");
  const input = document.getElementById("chat-input");
  input.value = `Inspect \`${selectedFileRel}\` in the workspace and explain what it does and any improvements.`;
  autoResizeComposer();
  input.focus();
});

async function saveCurrentFile() {
  if (!invoke || !selectedFileRel) return;
  const relPath = selectedFileRel;
  const content = document.getElementById("file-preview").value;
  const prevContent = lastSavedFileContent;
  const out = document.getElementById("term-output");
  const saveBtn = document.getElementById("save-file-btn");
  try {
    const msg = await timedInvoke("write_workspace_file", { relPath, content });
    lastSavedFileContent = content;
    out.textContent = msg;
    fileDirty = false;
    document.getElementById("preview-filename").textContent = relPath;
    updateEditorStatusBar();
    if (saveBtn) {
      saveBtn.textContent = "Saved!";
      setTimeout(() => { saveBtn.innerHTML = "Save <kbd>Ctrl+S</kbd>"; }, 1500);
    }
    showToast(`Saved ${relPath}`, prevContent !== content ? {
      actionLabel: "Undo",
      onAction: async () => {
        try {
          await timedInvoke("write_workspace_file", { relPath, content: prevContent });
          lastSavedFileContent = prevContent;
          if (selectedFileRel === relPath) {
            document.getElementById("file-preview").value = prevContent;
            fileDirty = false;
            document.getElementById("preview-filename").textContent = relPath;
            updateEditorStatusBar();
          }
          showToast(`Reverted ${relPath}`);
          refreshPatchTx();
        } catch (undoErr) {
          showToast(`Undo failed: ${undoErr}`, true);
        }
      },
    } : false);
    refreshPatchTx();
  } catch (err) {
    out.textContent = `Save error: ${err}`;
    showToast(`Save failed: ${err}`, true);
  }
}

document.getElementById("explorer-filter").addEventListener("input", debounce(() => {
  explorerPageLimit = FILE_PAGE_SIZE;
  renderExplorerList(lastExplorerEntries);
}, 180));

document.getElementById("file-preview").addEventListener("input", () => {
  if (!selectedFileRel) return;
  if (!fileDirty) {
    fileDirty = true;
    document.getElementById("preview-filename").textContent = `● ${selectedFileRel}`;
  }
  updateEditorStatusBar();
});

document.getElementById("file-preview").addEventListener("keydown", (e) => {
  if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "s") {
    e.preventDefault();
    saveCurrentFile();
  }
});

document.getElementById("save-file-btn").addEventListener("click", saveCurrentFile);

const termCmdInput = document.getElementById("term-cmd-input");
termCmdInput.addEventListener("keydown", (e) => {
  if (e.key === "Enter") {
    e.preventDefault();
    document.getElementById("term-run-btn").click();
  } else if (e.key === "ArrowUp" && termHistory.length) {
    e.preventDefault();
    termHistoryIdx = Math.min(termHistory.length - 1, termHistoryIdx + 1);
    termCmdInput.value = termHistory[termHistory.length - 1 - termHistoryIdx];
  } else if (e.key === "ArrowDown" && termHistoryIdx >= 0) {
    e.preventDefault();
    termHistoryIdx -= 1;
    termCmdInput.value = termHistoryIdx >= 0 ? termHistory[termHistory.length - 1 - termHistoryIdx] : "";
  }
});

document.getElementById("term-run-btn").addEventListener("click", async () => {
  if (!invoke) return;
  const cmd = termCmdInput.value.trim();
  if (!cmd) return;
  if (termHistory[termHistory.length - 1] !== cmd) termHistory.push(cmd);
  termHistoryIdx = -1;
  const out = document.getElementById("term-output");
  out.textContent = `Running: ${cmd}…`;
  try {
    out.textContent = await timedInvoke("run_workspace_command", { command: cmd });
  } catch (err) {
    out.textContent = `Error: ${err}`;
  }
});

const savedTheme = localStorage.getItem("pandora-theme") || "aurora";
document.body.setAttribute("data-theme", savedTheme);
const ts = document.getElementById("theme-select");
if (ts) ts.value = savedTheme;
document.getElementById("theme-select")?.addEventListener("change", (e) => {
  applyTheme(e.target.value);
});

document.getElementById("export-chat-btn").addEventListener("click", async () => {
  if (!invoke) return;
  const st = await timedInvoke("get_app_state");
  const md = (st.chat_history || [])
    .map((t) => `### ${t.role === "user" ? "User" : "Pandora"}\n\n${t.content}\n`)
    .join("\n---\n\n");
  try {
    if (!navigator.clipboard?.writeText) throw new Error("Clipboard unavailable");
    await navigator.clipboard.writeText(md || "# Empty Chat");
    document.getElementById("chat-status-line").textContent = "Chat transcript copied as Markdown.";
    showToast("Chat transcript copied as Markdown");
  } catch (err) {
    showToast(`Copy failed: ${err}`, true);
  }
});

// Activity filter & search
document.getElementById("panel-search-input")?.addEventListener("input", debounce(renderPanelsGrid, 180));
document.querySelectorAll("[data-panel-filter]").forEach((btn) => {
  btn.addEventListener("click", () => {
    panelHealthFilter = btn.dataset.panelFilter || "all";
    document.querySelectorAll("[data-panel-filter]").forEach((b) => {
      b.classList.toggle("active", b === btn);
    });
    renderPanelsGrid();
  });
});

document.getElementById("refresh-snapshot-btn")?.addEventListener("click", loadState);

document.querySelectorAll(".factory-run-btn").forEach((btn) => {
  btn.addEventListener("click", async () => {
    if (!invoke) return;
    const taskKind = btn.dataset.task;
    const dot = document.querySelector(`[data-task-card="${taskKind}"] .status-dot`);
    if (dot) dot.className = "status-dot running";
    window.__pandoraTaskMeta[taskKind] = { status: "running", ts: Date.now() };
    window.dispatchEvent(new CustomEvent("pandora:taskrun", { detail: { taskKind, status: "running" } }));
    btn.disabled = true;
    try {
      await invoke("run_factory_task", { taskKind });
      window.__pandoraTaskMeta[taskKind] = { status: "passed", ts: Date.now() };
      if (dot) dot.className = "status-dot passed";
      await loadState();
      showToast(`Task completed: ${taskKind}`);
      window.dispatchEvent(new CustomEvent("pandora:taskrun", { detail: { taskKind, status: "passed" } }));
    } catch (err) {
      window.__pandoraTaskMeta[taskKind] = { status: "failed", ts: Date.now() };
      if (dot) dot.className = "status-dot failed";
      showToast(`Task failed: ${err}`, true);
      window.dispatchEvent(new CustomEvent("pandora:taskrun", { detail: { taskKind, status: "failed" } }));
    } finally {
      btn.disabled = false;
    }
  });
});

function renderGitDiff(container, statusLines, diffText) {
  if (!container) return;
  container.innerHTML = "";
  const header = statusLines.length ? statusLines.join("\n") : "Working tree clean.";
  const combined = diffText ? `${header}\n\n${diffText}` : header;
  combined.split("\n").forEach((line) => {
    const span = document.createElement("span");
    let cls = "diff-line";
    if (line.startsWith("+++") || line.startsWith("---") || line.startsWith("diff --git") || line.startsWith("index ")) {
      cls += " meta";
    } else if (line.startsWith("@@")) {
      cls += " hunk";
    } else if (line.startsWith("+")) {
      cls += " add";
    } else if (line.startsWith("-")) {
      cls += " del";
    }
    span.className = cls;
    span.textContent = line;
    container.appendChild(span);
  });
}

async function refreshGitDiff() {
  if (!invoke) return;
  return deduped("git-diff", async () => {
    const view = document.getElementById("git-diff-view");
    try {
      const snap = await timedInvoke("get_git_review");
      renderGitDiff(view, snap.status_lines || [], snap.diff_text || "");
      window.__pandoraLastDiff = snap;
      window.dispatchEvent(new CustomEvent("pandora:diff", { detail: snap }));
    } catch (err) {
      if (view) view.textContent = `Error: ${err}`;
    }
  });
}
window.__pandoraRefreshGitDiff = refreshGitDiff;

async function refreshPatchTx() {
  if (!invoke) return;
  return deduped("patch-tx", async () => {
    const listEl = document.getElementById("tx-list");
    if (!listEl) return;
    try {
      const items = await timedInvoke("list_patch_transactions");
      window.__pandoraLastTx = items || [];
      listEl.innerHTML = "";
      if (!items || !items.length) {
        const empty = document.createElement("div");
        empty.className = "hint";
        empty.textContent = "No history yet. Save a file in Explore to create one.";
        listEl.appendChild(empty);
        window.dispatchEvent(new CustomEvent("pandora:tx", { detail: [] }));
        return;
      }
      items.forEach((tx) => {
        const row = document.createElement("div");
        row.className = "tx-row";
        const meta = document.createElement("div");
        meta.className = "tx-meta";
        const title = document.createElement("strong");
        title.textContent = `${tx.description} (${(tx.files_changed || []).length} file${(tx.files_changed || []).length === 1 ? "" : "s"})`;
        const sub = document.createElement("span");
        sub.className = "tx-id";
        sub.textContent = `${tx.tx_id} • ${tx.status}`;
        meta.appendChild(title);
        meta.appendChild(sub);
        row.appendChild(meta);
        if (tx.status === "applied") {
          const rb = document.createElement("button");
          rb.type = "button";
          rb.className = "m3-btn m3-btn-outlined m3-btn-sm";
          rb.textContent = "Undo";
          rb.addEventListener("click", async () => {
            rb.disabled = true;
            try {
              await timedInvoke("rollback_patch_transaction", { txId: tx.tx_id });
              showToast(`Undone ${tx.tx_id}`);
              await refreshPatchTx();
              await refreshGitDiff();
            } catch (err) {
              showToast(`Undo failed: ${err}`, true);
              rb.disabled = false;
            }
          });
          row.appendChild(rb);
        }
        listEl.appendChild(row);
      });
      window.dispatchEvent(new CustomEvent("pandora:tx", { detail: items }));
    } catch (err) {
      listEl.textContent = `History error: ${err}`;
    }
  });
}
window.__pandoraRefreshPatchTx = refreshPatchTx;

document.getElementById("refresh-tx-btn")?.addEventListener("click", refreshPatchTx);
document.getElementById("refresh-git-btn").addEventListener("click", () => {
  refreshGitDiff();
  refreshPatchTx();
});

document.getElementById("commit-msg-input")?.addEventListener("input", (e) => {
  clearFieldError(e.target, "commit-form-error");
});
document.getElementById("approve-commit-btn").addEventListener("click", async () => {
  const input = document.getElementById("commit-msg-input");
  const msg = (input?.value || "").trim();
  if (msg.length < 3) {
    setFieldError(input, "commit-form-error", "Commit message must be at least 3 characters.");
    input?.focus();
    return;
  }
  clearFieldError(input, "commit-form-error");
  if (!invoke) return;
  const view = document.getElementById("git-diff-view");
  try {
    view.textContent = await timedInvoke("commit_reviewed_changes", { message: msg });
    input.value = "";
    showToast("Reviewed changes committed");
  } catch (err) {
    view.textContent = `Commit error: ${err}`;
    setFieldError(input, "commit-form-error", `Commit error: ${err}`);
    showToast(`Commit error: ${err}`, true);
  }
});

[
  ["flag-jepa", "jepa_surprise_gating"],
  ["flag-check", "automated_check_brake"],
  ["flag-review", "cold_diff_review_brake"],
].forEach(([id, key]) => {
  document.getElementById(id).addEventListener("change", async (e) => {
    if (!invoke) return;
    await timedInvoke("set_feature_flag", { key, enabled: e.target.checked });
  });
});

document.getElementById("p-proto").addEventListener("change", (e) => {
  const v = e.target.value;
  const model = document.getElementById("p-model");
  const url = document.getElementById("p-url");
  if (v === "ollama") {
    model.value = "qwen2.5-coder:7b";
    url.value = "http://127.0.0.1:11434/v1";
  } else if (v === "gemini") {
    model.value = "gemini-2.5-flash";
    url.value = "https://generativelanguage.googleapis.com/v1beta";
  } else if (v === "openai") {
    model.value = "gpt-4o-mini";
    url.value = "https://api.openai.com/v1";
  } else if (v === "anthropic") {
    model.value = "claude-3-5-sonnet-latest";
    url.value = "https://api.anthropic.com/v1";
  }
  clearFieldError(model, "provider-form-error");
  clearFieldError(url, "provider-form-error");
});

document.getElementById("p-model")?.addEventListener("input", (e) => {
  clearFieldError(e.target, "provider-form-error");
});
document.getElementById("p-url")?.addEventListener("input", (e) => {
  clearFieldError(e.target, "provider-form-error");
});
document.getElementById("save-provider-btn").addEventListener("click", async () => {
  const modelEl = document.getElementById("p-model");
  const urlEl = document.getElementById("p-url");
  const modelId = (modelEl?.value || "").trim();
  const baseUrl = (urlEl?.value || "").trim();
  if (!modelId) {
    setFieldError(modelEl, "provider-form-error", "Model ID cannot be empty.");
    modelEl?.focus();
    return;
  }
  if (!/^https?:\/\//i.test(baseUrl)) {
    setFieldError(urlEl, "provider-form-error", "Base URL must start with http:// or https://.");
    urlEl?.focus();
    return;
  }
  clearFieldError(modelEl, "provider-form-error");
  clearFieldError(urlEl, "provider-form-error");
  if (!invoke) return;
  const status = document.getElementById("provider-save-status");
  const saveBtn = document.getElementById("save-provider-btn");
  try {
    const info = await timedInvoke("configure_provider", {
      protocol: document.getElementById("p-proto").value,
      modelId,
      baseUrl,
      apiKey: document.getElementById("p-key").value,
    });
    const pill = document.getElementById("active-provider-pill");
    if (pill) pill.textContent = `${info.protocol} ${info.model_id}`;
    status.textContent = "Provider configured in local memory.";
    if (saveBtn) {
      saveBtn.textContent = "Saved!";
      setTimeout(() => { saveBtn.textContent = "Save Provider"; }, 1500);
    }
    showToast(`Provider saved: ${info.model_id}`);
  } catch (err) {
    status.textContent = `Error: ${err}`;
    setFieldError(urlEl, "provider-form-error", `Provider error: ${err}`);
    showToast(`Provider error: ${err}`, true);
  }
});

const deleteDialog = document.getElementById("confirm-delete-dialog");
document.getElementById("delete-data-btn").addEventListener("click", () => {
  lastFocusedBeforeDelete = document.activeElement;
  deleteDialog.showModal();
});
deleteDialog.addEventListener("close", () => {
  lastFocusedBeforeDelete?.focus?.();
  lastFocusedBeforeDelete = null;
});
document.getElementById("cancel-delete-btn").addEventListener("click", () => deleteDialog.close());
document.getElementById("confirm-delete-btn").addEventListener("click", async () => {
  deleteDialog.close();
  if (!invoke) return;
  const statusEl = document.getElementById("delete-data-status");
  try {
    statusEl.textContent = await invoke("purge_local_data");
  } catch (err) {
    statusEl.textContent = `Error: ${err}`;
  }
});

// Command Palette
const paletteDialog = document.getElementById("command-palette-dialog");
const paletteSearch = document.getElementById("palette-search");
const paletteList = document.getElementById("palette-list");
let paletteActiveIdx = 0;

function applyTheme(theme) {
  document.body.setAttribute("data-theme", theme);
  const sel = document.getElementById("theme-select");
  if (sel) sel.value = theme;
  localStorage.setItem("pandora-theme", theme);
  window.dispatchEvent(new CustomEvent("pandora:theme", { detail: { theme } }));
  showToast(`Theme: ${theme === "light" ? "Light" : theme === "oled" ? "Black" : "Dark"}`);
}
window.__pandoraApplyTheme = applyTheme;

const paletteCommands = [
  { label: "New Chat", hint: "Alt+1", run: () => selectTab("chat") },
  { label: "Pull Requests", hint: "Review", run: () => selectTab("pulls") },
  { label: "Scheduled", hint: "Tasks", run: () => selectTab("scheduled") },
  { label: "Plugins", hint: "Packs", run: () => selectTab("plugins") },
  { label: "Explore", hint: "Alt+2", run: () => selectTab("explorer") },
  { label: "Activity", hint: "Alt+3", run: () => selectTab("cockpit") },
  { label: "Tasks", hint: "Alt+4", run: () => selectTab("factory") },
  { label: "Review", hint: "Diff", run: () => selectTab("review") },
  { label: "History & Undo", hint: "Checkpoints", run: () => selectTab("history") },
  { label: "Settings", hint: "Ctrl+,", run: () => selectTab("provider") },
  { label: "Privacy & Legal", hint: "Settings", run: () => selectTab("legal") },
  { label: "Toggle Sidebar", hint: "Layout", run: () => document.getElementById("sidebar-toggle-btn")?.click() },
  { label: "Refresh Activity", hint: "Runtime", run: () => loadState() },
  { label: "Sync Dots & Plugins", hint: "Activity", run: () => { selectTab("cockpit"); refreshDesktopDotsAndPlugins(); } },
  { label: "Refresh Review & History", hint: "Review", run: () => { selectTab("review"); refreshGitDiff(); refreshPatchTx(); } },
  { label: "Focus Browser URL Check", hint: "Settings", run: () => { window.__pandoraPendingSettingsSection = "browser"; selectTab("provider"); document.getElementById("desktop-browser-url")?.focus(); } },
  { label: "Run Chaos Probe", hint: "Tasks", run: () => document.querySelector('[data-task="chaos_probe"]')?.click() },
  { label: "Toggle UI Style (Spatial 3D / Neutral)", hint: "Appearance", run: () => document.getElementById("toggle-ui-mode-btn")?.click() },
  { label: "Run Integrity Check (PANOPTIKON)", hint: "Review", run: () => { selectTab("review"); document.getElementById("refresh-git-btn")?.click(); } },
  { label: "Open PatchTx & Handoffs", hint: "Tasks", run: () => { selectTab("factory"); document.getElementById("btn-refresh-factory")?.click(); } },
  { label: "Manage Pinned Invariants & Ignore Rules", hint: "Settings", run: () => { window.__pandoraPendingSettingsSection = "controls"; selectTab("provider"); } },
  { label: "Export Chat (Markdown)", hint: "Clipboard", run: () => document.getElementById("export-chat-btn")?.click() },
  { label: "Switch Theme: Dark", hint: "Theme", run: () => applyTheme("aurora") },
  { label: "Switch Theme: Black", hint: "Theme", run: () => applyTheme("oled") },
  { label: "Switch Theme: Light", hint: "Theme", run: () => applyTheme("light") },
];

function renderPaletteItems() {
  const q = paletteSearch.value.trim().toLowerCase();
  const matches = q
    ? paletteCommands.filter((c) => c.label.toLowerCase().includes(q) || c.hint.toLowerCase().includes(q))
    : paletteCommands;
  if (paletteActiveIdx >= matches.length) paletteActiveIdx = 0;
  paletteList.innerHTML = "";
  if (!matches.length) {
    const empty = document.createElement("div");
    empty.className = "palette-empty";
    empty.textContent = "No matching commands.";
    paletteList.appendChild(empty);
    lastPaletteMatches = [];
    return [];
  }
  matches.forEach((cmd, idx) => {
    const btn = document.createElement("button");
    btn.type = "button";
    btn.className = `palette-item${idx === paletteActiveIdx ? " active" : ""}`;
    btn.setAttribute("role", "option");
    const lbl = document.createElement("span");
    lbl.textContent = cmd.label;
    const hint = document.createElement("span");
    hint.className = "palette-hint";
    hint.textContent = cmd.hint;
    btn.appendChild(lbl);
    btn.appendChild(hint);
    btn.addEventListener("click", () => {
      closeCommandPalette();
      cmd.run();
    });
    paletteList.appendChild(btn);
  });
  lastPaletteMatches = matches;
  return matches;
}

function updatePaletteActiveItem() {
  const children = paletteList.children;
  for (let i = 0; i < children.length; i += 1) {
    const active = i === paletteActiveIdx;
    children[i].classList.toggle("active", active);
    if (active) children[i].scrollIntoView({ block: "nearest" });
  }
}

function openCommandPalette() {
  if (!paletteDialog) return;
  lastFocusedBeforePalette = document.activeElement;
  paletteSearch.value = "";
  paletteActiveIdx = 0;
  renderPaletteItems();
  paletteDialog.showModal();
  paletteSearch.focus();
}

function closeCommandPalette() {
  paletteDialog?.close();
  lastFocusedBeforePalette?.focus?.();
}

document.getElementById("cmd-palette-btn")?.addEventListener("click", openCommandPalette);
paletteSearch?.addEventListener("input", () => {
  paletteActiveIdx = 0;
  renderPaletteItems();
});
paletteSearch?.addEventListener("keydown", (e) => {
  const matches = lastPaletteMatches;
  if (e.key === "ArrowDown" && matches.length) {
    e.preventDefault();
    paletteActiveIdx = (paletteActiveIdx + 1) % matches.length;
    updatePaletteActiveItem();
  } else if (e.key === "ArrowUp" && matches.length) {
    e.preventDefault();
    paletteActiveIdx = (paletteActiveIdx - 1 + matches.length) % matches.length;
    updatePaletteActiveItem();
  } else if (e.key === "Escape") {
    e.preventDefault();
    closeCommandPalette();
  } else if (e.key === "Enter" && matches[paletteActiveIdx]) {
    e.preventDefault();
    const chosen = matches[paletteActiveIdx];
    closeCommandPalette();
    chosen.run();
  }
});
paletteDialog?.addEventListener("click", (e) => {
  if (e.target === paletteDialog) closeCommandPalette();
});
paletteDialog?.addEventListener("close", () => {
  lastFocusedBeforePalette?.focus?.();
});

if (listen) {
  listen("chat-status", (ev) => {
    document.getElementById("chat-status-line").textContent = String(ev.payload || "");
  });
}

// Harnesses & Handoffs
async function refreshHarnessesAndHandoffs() {
  if (!invoke) return;
  return deduped("harnesses", async () => {
    const hList = document.getElementById("harness-list");
    const hoList = document.getElementById("handoff-list");
    if (!hList || !hoList) return;
    try {
      const harnesses = await timedInvoke("list_acp_harnesses");
      hList.innerHTML = "";
      (harnesses || []).forEach((item) => {
        const chip = document.createElement("span");
        chip.className = item.installed ? "m3-chip" : "pack-chip";
        chip.textContent = `${item.spec.display_name} (${item.installed ? "installed" : "missing"})`;
        hList.appendChild(chip);
      });
    } catch (err) {
      hList.textContent = `Skill error: ${err}`;
    }
    try {
      const packets = await timedInvoke("list_harness_handoffs");
      hoList.innerHTML = "";
      if (!packets || !packets.length) {
        const empty = document.createElement("div");
        empty.className = "hint";
        empty.textContent = "No handoffs yet.";
        hoList.appendChild(empty);
        return;
      }
      packets.forEach((p) => {
        const row = document.createElement("div");
        row.className = "tx-row";
        const meta = document.createElement("div");
        meta.className = "tx-meta";
        const title = document.createElement("strong");
        title.textContent = `${p.from_harness} -> ${p.to_harness}: ${p.goal}`;
        const sub = document.createElement("span");
        sub.className = "tx-id";
        sub.textContent = `${p.handoff_id} • ${(p.patch_tx_ids || []).length} checkpoints linked`;
        meta.appendChild(title);
        meta.appendChild(sub);
        row.appendChild(meta);
        hoList.appendChild(row);
      });
    } catch (err) {
      hoList.textContent = `Handoff error: ${err}`;
    }
  });
}

document.getElementById("refresh-handoffs-btn")?.addEventListener("click", refreshHarnessesAndHandoffs);
document.getElementById("handoff-goal-input")?.addEventListener("input", (e) => {
  clearFieldError(e.target, "handoff-form-error");
});
document.getElementById("create-handoff-btn")?.addEventListener("click", async () => {
  const target = document.getElementById("handoff-target-select").value;
  const goalInput = document.getElementById("handoff-goal-input");
  const goal = (goalInput?.value || "").trim();
  if (goal.length < 3) {
    setFieldError(goalInput, "handoff-form-error", "Handoff goal must be at least 3 characters.");
    goalInput?.focus();
    return;
  }
  clearFieldError(goalInput, "handoff-form-error");
  if (!invoke) return;
  try {
    const pkt = await timedInvoke("create_harness_handoff", { toHarness: target, goal });
    goalInput.value = "";
    showToast(`Created handoff ${pkt.handoff_id}`);
    await refreshHarnessesAndHandoffs();
  } catch (err) {
    setFieldError(goalInput, "handoff-form-error", `Handoff failed: ${err}`);
    showToast(`Handoff failed: ${err}`, true);
  }
});

// Unified Operations API helper: prefers native Tauri IPC (avoids unauthenticated loopback POST 401s).
async function callDotApi(tauriCmd, tauriArgs, httpPath, httpOpts = {}) {
  const t0 = performance.now();
  try {
    if (invoke) {
      return await invoke(tauriCmd, tauriArgs);
    }
    const res = await fetchWithBackoff(`${DOTS_BRIDGE_BASE}${httpPath}`, {
      headers: { "Content-Type": "application/json", ...(httpOpts.headers || {}) },
      ...httpOpts,
    }, 2);
    const data = await res.json().catch(() => ({}));
    if (!res.ok) throw new Error(data.error || `HTTP ${res.status}`);
    return data;
  } finally {
    recordLatencyMs(performance.now() - t0);
  }
}

function setDesktopDotsFeedback(msg, tone = "ok") {
  const el = document.getElementById("desktop-dots-feedback");
  if (!el) return;
  el.textContent = msg;
  el.className = `hint${tone === "err" ? " err" : tone === "warn" ? " warn" : " ok"}`;
}

// Accessible Redirect Dialog
const redirectDialog = document.getElementById("dot-redirect-dialog");
const redirectInput = document.getElementById("dot-redirect-input");
const redirectTitle = document.getElementById("dot-redirect-title");

function openRedirectDialog(dotId) {
  if (!redirectDialog) return;
  redirectTargetDotId = dotId;
  lastFocusedBeforeRedirect = document.activeElement;
  if (redirectTitle) redirectTitle.textContent = `Redirect ${dotId}`;
  if (redirectInput) redirectInput.value = "";
  redirectDialog.showModal();
  redirectInput?.focus();
}

redirectDialog?.addEventListener("close", () => {
  lastFocusedBeforeRedirect?.focus?.();
  lastFocusedBeforeRedirect = null;
});
document.getElementById("cancel-redirect-btn")?.addEventListener("click", () => redirectDialog?.close());
document.getElementById("confirm-redirect-btn")?.addEventListener("click", async () => {
  const instruction = (redirectInput?.value || "").trim();
  if (!instruction || !redirectTargetDotId) {
    redirectInput?.focus();
    return;
  }
  const dotId = redirectTargetDotId;
  redirectDialog?.close();
  try {
    await callDotApi(
      "redirect_dot",
      { dotId, instruction },
      "/api/dots/redirect",
      { method: "POST", body: JSON.stringify({ dot_id: dotId, instruction }) },
    );
    setDesktopDotsFeedback(`Redirected ${dotId}`, "ok");
    showToast(`Redirected ${dotId}`);
    await refreshDesktopDotsAndPlugins();
  } catch (e) {
    setDesktopDotsFeedback(`Redirect failed: ${e.message || e}`, "err");
  }
});
redirectInput?.addEventListener("keydown", (e) => {
  if (e.key === "Enter") {
    e.preventDefault();
    document.getElementById("confirm-redirect-btn")?.click();
  }
});

async function refreshDesktopDotsAndPlugins() {
  const summary = document.getElementById("dots-summary-line");
  const dotsEl = document.getElementById("desktop-dots-list");
  const packsEl = document.getElementById("desktop-plugins-list");
  if (!summary || !dotsEl || !packsEl) return;
  return deduped("dots-and-plugins", async () => {
    try {
      const [dotsData, packsData, brData] = await Promise.all([
        callDotApi("list_dots", {}, "/api/dots"),
        callDotApi("list_vertical_plugins", {}, "/api/plugins/verticals"),
        callDotApi("get_browser_status", {}, "/api/browser/status"),
      ]);
      const dots = Array.isArray(dotsData.dots) ? dotsData.dots : [];
      const packs = Array.isArray(packsData.packs) ? packsData.packs : [];
      const onCount = packs.filter((p) => p.enabled).length;
      const geckoLabel = brData.gecko_binary ? "READY" : `SOCKS5 :${brData.tor_socks_port || 9050}`;
      summary.textContent = `Dots: ${dots.length} • Packs: ${onCount}/${packs.length} on • Gecko: ${geckoLabel}`;

      withRenderBoundary(dotsEl, "Always-On Dots", () => {
        dotsEl.innerHTML = "";
        if (!dots.length) {
          const empty = document.createElement("div");
          empty.className = "hint";
          empty.textContent = "No active Dots yet — spawn one above.";
          dotsEl.appendChild(empty);
          return;
        }
        dots.forEach((d) => {
          const hasTakeover = Boolean(d.pending_takeover);
          const item = document.createElement("div");
          item.className = `dot-item${hasTakeover ? " takeover" : ""}`;

          const head = document.createElement("div");
          head.className = "dot-item-head";
          const name = document.createElement("strong");
          name.textContent = `${d.name || d.dot_id}`;
          const pill = document.createElement("span");
          pill.className = `m3-chip${hasTakeover ? " warn" : ""}`;
          pill.textContent = `${String(d.state || "unknown").toUpperCase()}${hasTakeover ? " • TAKEOVER" : ""}`;
          head.appendChild(name);
          head.appendChild(pill);

          const goal = document.createElement("div");
          goal.className = "dot-goal";
          goal.textContent = d.goal || "";
          const meta = document.createElement("div");
          meta.className = "dot-meta";
          meta.textContent = `${d.dot_id} • ${(d.flight_log || []).length} flight-log steps`;

          const actions = document.createElement("div");
          actions.className = "dot-actions";
          const mkBtn = (label, cls, fn) => {
            const b = document.createElement("button");
            b.type = "button";
            b.className = `m3-btn ${cls} m3-btn-xs`;
            b.textContent = label;
            b.addEventListener("click", fn);
            return b;
          };
          actions.appendChild(mkBtn("Pause", "m3-btn-outlined", async () => {
            try {
              await callDotApi("pause_dot", { dotId: d.dot_id, reason: "desktop pause" }, "/api/dots/pause", { method: "POST", body: JSON.stringify({ dot_id: d.dot_id, reason: "desktop pause" }) });
              setDesktopDotsFeedback(`Paused ${d.dot_id}`, "ok");
              showToast(`Paused ${d.dot_id}`, {
                actionLabel: "Undo",
                onAction: async () => {
                  try {
                    await callDotApi("resume_dot", { dotId: d.dot_id }, "/api/dots/resume", { method: "POST", body: JSON.stringify({ dot_id: d.dot_id }) });
                    setDesktopDotsFeedback(`Resumed ${d.dot_id}`, "ok");
                    await refreshDesktopDotsAndPlugins();
                  } catch (err) {
                    setDesktopDotsFeedback(`Undo resume failed: ${err.message || err}`, "err");
                  }
                },
              });
              await refreshDesktopDotsAndPlugins();
            } catch (e) { setDesktopDotsFeedback(`Pause failed: ${e.message || e}`, "err"); }
          }));
          actions.appendChild(mkBtn("Resume", "m3-btn-outlined", async () => {
            try {
              await callDotApi("resume_dot", { dotId: d.dot_id }, "/api/dots/resume", { method: "POST", body: JSON.stringify({ dot_id: d.dot_id }) });
              setDesktopDotsFeedback(`Resumed ${d.dot_id}`, "ok");
              showToast(`Resumed ${d.dot_id}`, {
                actionLabel: "Undo",
                onAction: async () => {
                  try {
                    await callDotApi("pause_dot", { dotId: d.dot_id, reason: "undo resume" }, "/api/dots/pause", { method: "POST", body: JSON.stringify({ dot_id: d.dot_id, reason: "undo resume" }) });
                    setDesktopDotsFeedback(`Paused ${d.dot_id}`, "ok");
                    await refreshDesktopDotsAndPlugins();
                  } catch (err) {
                    setDesktopDotsFeedback(`Undo pause failed: ${err.message || err}`, "err");
                  }
                },
              });
              await refreshDesktopDotsAndPlugins();
            } catch (e) { setDesktopDotsFeedback(`Resume failed: ${e.message || e}`, "err"); }
          }));
          actions.appendChild(mkBtn("Redirect", "m3-btn-outlined", () => openRedirectDialog(d.dot_id)));
          actions.appendChild(mkBtn("Approve", "m3-btn-tonal", async () => {
            try {
              await callDotApi("approve_dot_takeover", { dotId: d.dot_id }, "/api/dots/approve", { method: "POST", body: JSON.stringify({ dot_id: d.dot_id }) });
              setDesktopDotsFeedback(`Approved ${d.dot_id}`, "ok");
              await refreshDesktopDotsAndPlugins();
            } catch (e) { setDesktopDotsFeedback(`Approve failed: ${e.message || e}`, "err"); }
          }));
          actions.appendChild(mkBtn("Verify Log", "m3-btn-outlined", async () => {
            try {
              const v = await callDotApi("verify_dot_log", { dotId: d.dot_id }, "/api/dots/verify", { method: "POST", body: JSON.stringify({ dot_id: d.dot_id }) });
              setDesktopDotsFeedback(`${d.dot_id} flight log: ${v.valid ? "VERIFIED" : "TAMPERED"} (${v.steps || 0} steps)`, v.valid ? "ok" : "err");
            } catch (e) { setDesktopDotsFeedback(`Verify failed: ${e.message || e}`, "err"); }
          }));

          item.appendChild(head);
          item.appendChild(goal);
          item.appendChild(meta);
          item.appendChild(actions);
          dotsEl.appendChild(item);
        });
      }, refreshDesktopDotsAndPlugins);

      window.__pandoraLastDots = dots;
      window.__pandoraLastPacks = packs;
      window.__pandoraTogglePlugin = async (packId, targetEnabled) => {
        await callDotApi(
          "toggle_vertical_plugin",
          { packId, enabled: targetEnabled },
          "/api/plugins/verticals/toggle",
          { method: "POST", body: JSON.stringify({ pack_id: packId, enabled: targetEnabled }) },
        );
        await refreshDesktopDotsAndPlugins();
      };
      window.dispatchEvent(new CustomEvent("pandora:ops", { detail: { dots, packs, browser: brData } }));
    } catch (err) {
      setDesktopDotsFeedback(`Dots service offline: ${err.message || err}`, "warn");
    }
  });
}

document.getElementById("refresh-dots-btn")?.addEventListener("click", refreshDesktopDotsAndPlugins);
document.getElementById("desktop-dot-name")?.addEventListener("input", (e) => {
  clearFieldError(e.target, "dot-form-error");
});
document.getElementById("desktop-dot-goal")?.addEventListener("input", (e) => {
  clearFieldError(e.target, "dot-form-error");
});
document.getElementById("desktop-dot-spawn-btn")?.addEventListener("click", async () => {
  const nameEl = document.getElementById("desktop-dot-name");
  const goalEl = document.getElementById("desktop-dot-goal");
  const name = (nameEl?.value || "").trim();
  const goal = (goalEl?.value || "").trim();
  if (name.length < 2) {
    setFieldError(nameEl, "dot-form-error", "Dot name must be at least 2 characters.");
    nameEl?.focus();
    return;
  }
  if (goal.length < 3) {
    setFieldError(goalEl, "dot-form-error", "Dot goal must be at least 3 characters.");
    goalEl?.focus();
    return;
  }
  clearFieldError(nameEl, "dot-form-error");
  clearFieldError(goalEl, "dot-form-error");
  try {
    const res = await callDotApi(
      "spawn_dot",
      { name, goal },
      "/api/dots/spawn",
      { method: "POST", body: JSON.stringify({ name, goal }) },
    );
    if (nameEl) nameEl.value = "";
    if (goalEl) goalEl.value = "";
    setDesktopDotsFeedback(`Spawned ${res.dot?.dot_id || name}`, "ok");
    showToast(`Spawned Dot: ${name}`);
    await refreshDesktopDotsAndPlugins();
  } catch (e) {
    setFieldError(nameEl, "dot-form-error", `Spawn failed: ${e.message || e}`);
    setDesktopDotsFeedback(`Spawn failed: ${e.message || e}`, "err");
  }
});

document.getElementById("desktop-browser-url")?.addEventListener("input", (e) => {
  clearFieldError(e.target, "browser-url-error");
});
document.getElementById("desktop-browser-check-btn")?.addEventListener("click", async () => {
  const input = document.getElementById("desktop-browser-url");
  const out = document.getElementById("desktop-browser-result");
  const url = (input?.value || "").trim();
  if (!url || !/^https?:\/\//i.test(url)) {
    setFieldError(input, "browser-url-error", "Enter a valid http:// or https:// URL (including .onion v3).");
    input?.focus();
    return;
  }
  clearFieldError(input, "browser-url-error");
  if (!out) return;
  try {
    const data = await callDotApi(
      "check_browser_url",
      { url },
      "/api/browser/check-url",
      { method: "POST", body: JSON.stringify({ url }) },
    );
    if (data.allowed && data.target) {
      const isOnion = Boolean(data.target.is_onion_v3);
      out.textContent = `${isOnion ? "TOR .ONION v3 (HITL REQUIRED)" : "CLEARNET OK"} → ${data.target.canonical_url}`;
      out.className = `url-verdict ${isOnion ? "warn" : "ok"}`;
    } else {
      out.textContent = `BLOCKED: ${data.error || "invalid url"}`;
      out.className = "url-verdict err";
    }
  } catch (e) {
    out.textContent = `Check failed: ${e.message || e}`;
    out.className = "url-verdict err";
  }
});

document.getElementById("desktop-sanitize-btn")?.addEventListener("click", async () => {
  const html = document.getElementById("desktop-sanitize-input")?.value || "";
  const out = document.getElementById("desktop-sanitize-output");
  if (!out) return;
  try {
    const data = await callDotApi(
      "sanitize_browser_html",
      { html },
      "/api/browser/sanitize",
      { method: "POST", body: JSON.stringify({ html }) },
    );
    out.textContent = JSON.stringify(data.sanitized ?? data, null, 2);
  } catch (e) {
    out.textContent = `Sanitize failed: ${e.message || e}`;
  }
});

// Local runtime error ring buffer listeners
window.addEventListener("error", (ev) => {
  recordLocalError("window", ev.error || ev.message || "Unhandled error");
});
window.addEventListener("unhandledrejection", (ev) => {
  recordLocalError("promise", ev.reason || "Unhandled rejection");
});
document.getElementById("clear-errors-btn")?.addEventListener("click", () => {
  localErrorRing.length = 0;
  renderLocalErrors();
});

// Offline status banner
function syncOfflineBanner() {
  const banner = document.getElementById("offline-banner");
  if (banner) banner.hidden = navigator.onLine !== false;
}
window.addEventListener("online", syncOfflineBanner);
window.addEventListener("offline", syncOfflineBanner);
syncOfflineBanner();

// Deep-link tab hash navigation
// Route aliases: new names + legacy routes (/software-factory -> /tasks, /mission-control -> /activity)
const TAB_ALIASES = {
  chat: "chat", threads: "chat", "new-chat": "chat",
  explorer: "explorer", explore: "explorer", projects: "explorer",
  cockpit: "cockpit", activity: "cockpit", "mission-control": "cockpit",
  factory: "factory", tasks: "factory", "software-factory": "factory",
  review: "review",
  history: "history", handoffs: "history",
  provider: "provider", settings: "provider", controls: "provider",
  legal: "legal",
  pulls: "pulls", "pull-requests": "pulls",
  scheduled: "scheduled",
  plugins: "plugins",
};
function applyTabFromHash() {
  const pathMatch = String(location.pathname || "").match(/\/(software-factory|mission-control)\/?$/i);
  if (pathMatch) {
    const slug = pathMatch[1].toLowerCase();
    const target = TAB_ALIASES[slug];
    const canonical = slug === "software-factory" ? "tasks" : "activity";
    history.replaceState(null, "", `#/${canonical}`);
    selectTab(target, false);
    return;
  }
  const m = String(location.hash || "").match(/^#(?:tab=|\/)([a-z-]+)$/);
  const raw = m && m[1].toLowerCase();
  const target = raw && TAB_ALIASES[raw];
  if (target && tabOrder.includes(target)) {
    selectTab(raw, false);
    const canonical = {
      chat: "chat", explorer: "explore", cockpit: "activity", factory: "tasks",
      review: "review", history: "history",
      provider: "settings", legal: "settings", pulls: "pulls", scheduled: "scheduled", plugins: "plugins",
    }[target];
    if (canonical && ["software-factory", "mission-control"].includes(raw)) {
      history.replaceState(null, "", `#/${canonical}`);
    }
  }
}
window.addEventListener("hashchange", applyTabFromHash);
applyTabFromHash();

// Keep New Chat composer clean & empty on /new-chat or fresh empty load
const chatDraftInput = document.getElementById("chat-input");
if (chatDraftInput) {
  const isNewChatRoute = /^#(?:tab=|\/)?(?:new-chat|chat)?$/i.test(String(location.hash || ""));
  if (isNewChatRoute) {
    chatDraftInput.value = "";
    try { localStorage.removeItem(CHAT_DRAFT_KEY); } catch (_) {}
  } else {
    try {
      const savedDraft = localStorage.getItem(CHAT_DRAFT_KEY);
      if (savedDraft) {
        chatDraftInput.value = savedDraft;
        autoResizeComposer();
      }
    } catch (_) {}
  }
}

loadState();