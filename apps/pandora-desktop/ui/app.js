const invoke = window.__TAURI__?.core?.invoke;
const listen = window.__TAURI__?.event?.listen;
const tabOrder = ["chat", "explorer", "cockpit", "factory", "provider", "legal"];

let currentRelDir = "";
let selectedFileRel = "";
let fileDirty = false;
let lastExplorerEntries = [];
let lastFocusedBeforePalette = null;
let lastFocusedBeforeDelete = null;
let lastRenderedChatKey = "";
let lastPaletteMatches = [];

function showToast(message, isError = false) {
  const region = document.getElementById("toast-region");
  if (!region) return;
  const el = document.createElement("div");
  el.className = `toast${isError ? " error" : ""}`;
  el.textContent = message;
  region.appendChild(el);
  setTimeout(() => {
    let removed = false;
    const removeNow = () => {
      if (removed) return;
      removed = true;
      el.remove();
    };
    el.addEventListener("transitionend", removeNow, { once: true });
    el.classList.add("leaving");
    setTimeout(removeNow, 240);
  }, 2600);
}

function selectTab(name) {
  document.querySelectorAll(".m3-nav-item").forEach((b) => {
    const active = b.dataset.tab === name;
    b.classList.toggle("active", active);
    b.setAttribute("aria-selected", active ? "true" : "false");
  });
  document.querySelectorAll(".tab").forEach((s) => {
    const active = s.id === `tab-${name}`;
    s.classList.toggle("active", active);
    s.hidden = !active;
  });
}

const navButtons = Array.from(document.querySelectorAll(".m3-nav-item"));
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

document.addEventListener("keydown", (e) => {
  if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "k") {
    e.preventDefault();
    openCommandPalette();
  } else if (e.altKey && e.key >= "1" && e.key <= "6") {
    e.preventDefault();
    const target = tabOrder[Number(e.key) - 1];
    if (target) selectTab(target);
  }
});

function renderSafeContent(container, text) {
  const parts = String(text).split(/```([a-zA-Z0-9_-]*)\n?([\s\S]*?)```/g);
  for (let i = 0; i < parts.length; i += 3) {
    const prose = parts[i];
    if (prose && prose.trim()) {
      const p = document.createElement("p");
      p.textContent = prose.trim();
      container.appendChild(p);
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
      copyBtn.onclick = () => {
        navigator.clipboard?.writeText(code);
        copyBtn.textContent = "Copied";
        setTimeout(() => { copyBtn.textContent = "Copy"; }, 1200);
      };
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
  return `${(bytes / 1024).toFixed(1)} KB`;
}

function renderState(state) {
  document.getElementById("ws-path-input").value = state.workspace_root || "";
  document.getElementById("active-provider-pill").textContent =
    `${state.provider.protocol} • ${state.provider.model_id}`;

  const snap = state.cockpit;
  document.getElementById("m-panels").textContent = snap.panel_count ?? "—";
  document.getElementById("m-healthy").textContent = snap.healthy_panels ?? "—";
  document.getElementById("m-jepa").textContent =
    snap.jepa_surprise != null ? Number(snap.jepa_surprise).toFixed(3) : "0.000";
  document.getElementById("m-vicreg").textContent =
    snap.jepa_vicreg_loss != null ? Number(snap.jepa_vicreg_loss).toFixed(4) : "0.0000";

  const grid = document.getElementById("panels-grid");
  grid.innerHTML = "";
  (snap.panels || []).forEach((p) => {
    const card = document.createElement("div");
    card.className = "m3-card";
    const h3 = document.createElement("h3");
    h3.textContent = p.title || p.kind || "Panel";
    const badge = document.createElement("span");
    badge.className = "m3-chip";
    badge.textContent = p.health || "Healthy";
    card.appendChild(h3);
    card.appendChild(badge);
    grid.appendChild(card);
  });

  if (state.feature_flags) {
    document.getElementById("flag-jepa").checked = !!state.feature_flags.jepa_surprise_gating;
    document.getElementById("flag-check").checked = !!state.feature_flags.automated_check_brake;
    document.getElementById("flag-review").checked = !!state.feature_flags.cold_diff_review_brake;
  }

  const runsEl = document.getElementById("factory-runs-list");
  if (runsEl && state.factory_runs) {
    runsEl.innerHTML = "";
    state.factory_runs.slice().reverse().slice(0, 6).forEach((r) => {
      const div = document.createElement("div");
      div.className = "run-item";
      div.textContent = `#${r.run_id} [${r.task_kind}] ${r.status.toUpperCase()} — ${r.summary}`;
      runsEl.appendChild(div);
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
  if (history.length > 0 && chatKey !== lastRenderedChatKey) {
    lastRenderedChatKey = chatKey;
    thread.innerHTML = "";
    history.forEach((turn) => {
      const box = document.createElement("div");
      box.className = `chat-msg ${turn.role === "user" ? "user" : "assistant"}`;
      if (turn.role !== "user") {
        const meta = document.createElement("div");
        meta.className = "chat-meta";
        const tools = turn.tools_used?.length ? ` • tools: ${turn.tools_used.join(", ")}` : "";
        meta.textContent = `Pandora • ${turn.turns} turns • ${turn.tool_calls} tool calls${tools}`;
        box.appendChild(meta);
      }
      const body = document.createElement("div");
      body.className = "chat-body";
      renderSafeContent(body, turn.content);
      box.appendChild(body);
      thread.appendChild(box);
    });
    thread.scrollTop = thread.scrollHeight;
  } else if (history.length === 0 && lastRenderedChatKey !== "") {
    lastRenderedChatKey = "";
    thread.innerHTML = "";
  }
}

async function loadState() {
  if (!invoke) return;
  const st = await invoke("get_app_state");
  renderState(st);
  await loadExplorer(currentRelDir);
}

function renderExplorerList(entries) {
  const listEl = document.getElementById("file-list");
  const filter = (document.getElementById("explorer-filter")?.value || "").trim().toLowerCase();
  listEl.innerHTML = "";
  const visible = filter
    ? entries.filter((entry) => entry.name.toLowerCase().includes(filter))
    : entries;

  if (visible.length === 0) {
    listEl.innerHTML = '<div class="hint">No matching files.</div>';
    return;
  }

  visible.forEach((entry) => {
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
    btn.onclick = async () => {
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
        const content = await invoke("read_workspace_file", { relPath: entry.rel_path });
        document.getElementById("file-preview").value = content;
      }
    };
    listEl.appendChild(btn);
  });
}

async function loadExplorer(relPath) {
  if (!invoke) return;
  currentRelDir = relPath;
  document.getElementById("explorer-cwd").textContent = "/" + relPath;
  const listEl = document.getElementById("file-list");
  try {
    lastExplorerEntries = await invoke("list_workspace_entries", { relPath });
    renderExplorerList(lastExplorerEntries);
  } catch (err) {
    listEl.innerHTML = `<div class="hint">${err}</div>`;
  }
}

async function sendChat() {
  if (!invoke) return;
  const input = document.getElementById("chat-input");
  const prompt = input.value.trim();
  if (!prompt) return;
  const btn = document.getElementById("send-chat-btn");
  btn.disabled = true;
  input.value = "";
  const statusLine = document.getElementById("chat-status-line");
  statusLine.textContent = "Running embedded Pandora AgentLoop…";
  const thread = document.getElementById("chat-thread");
  const hero = thread.querySelector(".chat-hero");
  if (hero) hero.remove();
  const skel = document.createElement("div");
  skel.className = "skeleton-msg";
  skel.innerHTML = '<div class="skeleton-line"></div><div class="skeleton-line short"></div>';
  thread.appendChild(skel);
  thread.scrollTop = thread.scrollHeight;
  try {
    const nextState = await invoke("send_chat_message", { prompt });
    renderState(nextState);
    statusLine.textContent = "Zero telemetry • Local-first execution";
  } catch (err) {
    skel.remove();
    input.value = prompt;
    input.focus();
    statusLine.textContent = `Error: ${err}`;
  } finally {
    btn.disabled = false;
  }
}

document.querySelectorAll(".prompt-chip").forEach((chip) => {
  chip.addEventListener("click", () => {
    const input = document.getElementById("chat-input");
    input.value = chip.dataset.prompt || "";
    sendChat();
  });
});

document.getElementById("send-chat-btn").addEventListener("click", sendChat);
document.getElementById("chat-input").addEventListener("keydown", (e) => {
  if (e.key === "Enter" && !e.shiftKey) {
    e.preventDefault();
    sendChat();
  }
});

document.getElementById("clear-chat-btn").addEventListener("click", async () => {
  if (!invoke) return;
  await invoke("clear_chat_history");
  const st = await invoke("get_app_state");
  renderState(st);
});

document.getElementById("session-select")?.addEventListener("change", async (e) => {
  if (!invoke) return;
  const st = await invoke("select_session", { sessionId: e.target.value });
  renderState(st);
  showToast(`Session: ${e.target.value}`);
});

document.getElementById("new-session-btn")?.addEventListener("click", async () => {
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
  input.focus();
});

async function saveCurrentFile() {
  if (!invoke || !selectedFileRel) return;
  const content = document.getElementById("file-preview").value;
  const out = document.getElementById("term-output");
  try {
    const msg = await invoke("write_workspace_file", { relPath: selectedFileRel, content });
    out.textContent = msg;
    fileDirty = false;
    document.getElementById("preview-filename").textContent = selectedFileRel;
    showToast(`Saved ${selectedFileRel}`);
    refreshPatchTx();
  } catch (err) {
    out.textContent = `Save error: ${err}`;
    showToast(`Save failed: ${err}`, true);
  }
}

document.getElementById("explorer-filter").addEventListener("input", () => {
  renderExplorerList(lastExplorerEntries);
});

document.getElementById("file-preview").addEventListener("input", () => {
  if (!selectedFileRel || fileDirty) return;
  fileDirty = true;
  document.getElementById("preview-filename").textContent = `● ${selectedFileRel}`;
});

document.getElementById("file-preview").addEventListener("keydown", (e) => {
  if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "s") {
    e.preventDefault();
    saveCurrentFile();
  }
});

document.getElementById("save-file-btn").addEventListener("click", saveCurrentFile);

document.getElementById("term-cmd-input").addEventListener("keydown", (e) => {
  if (e.key === "Enter") {
    e.preventDefault();
    document.getElementById("term-run-btn").click();
  }
});

document.getElementById("term-run-btn").addEventListener("click", async () => {
  if (!invoke) return;
  const cmd = document.getElementById("term-cmd-input").value.trim();
  if (!cmd) return;
  const out = document.getElementById("term-output");
  out.textContent = `Running: ${cmd}…`;
  try {
    out.textContent = await invoke("run_workspace_command", { command: cmd });
  } catch (err) {
    out.textContent = `Error: ${err}`;
  }
});

const savedTheme = localStorage.getItem("pandora-theme");
if (savedTheme) {
  document.body.setAttribute("data-theme", savedTheme);
  document.getElementById("theme-select").value = savedTheme;
}

document.getElementById("theme-select").addEventListener("change", (e) => {
  applyTheme(e.target.value);
});

document.getElementById("export-chat-btn").addEventListener("click", async () => {
  if (!invoke) return;
  const st = await invoke("get_app_state");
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

document.getElementById("refresh-snapshot-btn").addEventListener("click", loadState);

document.querySelectorAll(".factory-run-btn").forEach((btn) => {
  btn.addEventListener("click", async () => {
    if (!invoke) return;
    btn.disabled = true;
    try {
      await invoke("run_factory_task", { taskKind: btn.dataset.task });
      await loadState();
      showToast(`Factory task completed: ${btn.dataset.task}`);
    } catch (err) {
      showToast(`Factory task failed: ${err}`, true);
    } finally {
      btn.disabled = false;
    }
  });
});

async function refreshGitDiff() {
  if (!invoke) return;
  const view = document.getElementById("git-diff-view");
  try {
    const snap = await invoke("get_git_review");
    const header = snap.status_lines.length
      ? snap.status_lines.join("\n") + "\n\n"
      : "Working tree clean.\n";
    view.textContent = header + (snap.diff_text || "");
  } catch (err) {
    view.textContent = `Error: ${err}`;
  }
}

async function refreshPatchTx() {
  if (!invoke) return;
  const listEl = document.getElementById("tx-list");
  if (!listEl) return;
  try {
    const items = await invoke("list_patch_transactions");
    listEl.innerHTML = "";
    if (!items || !items.length) {
      const empty = document.createElement("div");
      empty.className = "hint";
      empty.textContent = "No checkpointed patch transactions yet. Save a file in Workspace to create one.";
      listEl.appendChild(empty);
      return;
    }
    items.forEach((tx) => {
      const row = document.createElement("div");
      row.className = "tx-row";
      const meta = document.createElement("div");
      meta.className = "tx-meta";
      const title = document.createElement("strong");
      title.textContent = `${tx.description} (${tx.files_changed.length} file)`;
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
        rb.textContent = "Rollback";
        rb.onclick = async () => {
          rb.disabled = true;
          try {
            await invoke("rollback_patch_transaction", { txId: tx.tx_id });
            showToast(`Rolled back ${tx.tx_id}`);
            await refreshPatchTx();
          } catch (err) {
            showToast(`Rollback failed: ${err}`, true);
            rb.disabled = false;
          }
        };
        row.appendChild(rb);
      }
      listEl.appendChild(row);
    });
  } catch (err) {
    listEl.textContent = `Tx error: ${err}`;
  }
}

document.getElementById("refresh-tx-btn")?.addEventListener("click", refreshPatchTx);
document.getElementById("refresh-git-btn").addEventListener("click", () => {
  refreshGitDiff();
  refreshPatchTx();
});

document.getElementById("approve-commit-btn").addEventListener("click", async () => {
  if (!invoke) return;
  const input = document.getElementById("commit-msg-input");
  const msg = input.value.trim();
  if (!msg) {
    input.focus();
    showToast("Enter a commit message first", true);
    return;
  }
  const view = document.getElementById("git-diff-view");
  try {
    view.textContent = await invoke("commit_reviewed_changes", { message: msg });
    input.value = "";
    showToast("Reviewed changes committed");
  } catch (err) {
    view.textContent = `Commit error: ${err}`;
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
    await invoke("set_feature_flag", { key, enabled: e.target.checked });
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
});

document.getElementById("save-provider-btn").addEventListener("click", async () => {
  if (!invoke) return;
  const status = document.getElementById("provider-save-status");
  try {
    const info = await invoke("configure_provider", {
      protocol: document.getElementById("p-proto").value,
      modelId: document.getElementById("p-model").value,
      baseUrl: document.getElementById("p-url").value,
      apiKey: document.getElementById("p-key").value,
    });
    document.getElementById("active-provider-pill").textContent = `${info.protocol} • ${info.model_id}`;
    status.textContent = "Provider configured in local memory.";
    showToast(`Provider saved: ${info.model_id}`);
  } catch (err) {
    status.textContent = `Error: ${err}`;
    showToast(`Provider error: ${err}`, true);
  }
});

const deleteDialog = document.getElementById("confirm-delete-dialog");
document.getElementById("delete-data-btn").addEventListener("click", () => {
  lastFocusedBeforeDelete = document.activeElement;
  deleteDialog.showModal();
});
deleteDialog.addEventListener("close", () => {
  if (lastFocusedBeforeDelete && typeof lastFocusedBeforeDelete.focus === "function") {
    lastFocusedBeforeDelete.focus();
  }
  lastFocusedBeforeDelete = null;
});
document.getElementById("cancel-delete-btn").addEventListener("click", () => {
  deleteDialog.close();
});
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

const paletteDialog = document.getElementById("command-palette-dialog");
const paletteSearch = document.getElementById("palette-search");
const paletteList = document.getElementById("palette-list");
let paletteActiveIdx = 0;

const paletteCommands = [
  { label: "Go to Agent Chat", hint: "Alt+1", run: () => selectTab("chat") },
  { label: "Go to Workspace Explorer", hint: "Alt+2", run: () => selectTab("explorer") },
  { label: "Go to Mission Control", hint: "Alt+3", run: () => selectTab("cockpit") },
  { label: "Go to Software Factory", hint: "Alt+4", run: () => selectTab("factory") },
  { label: "Go to Model & Provider", hint: "Alt+5", run: () => selectTab("provider") },
  { label: "Go to Privacy & Legal", hint: "Alt+6", run: () => selectTab("legal") },
  { label: "Refresh Mission Control Snapshot", hint: "Runtime", run: () => loadState() },
  { label: "Run Factory Chaos Probe", hint: "Factory", run: () => document.querySelector('[data-task="chaos_probe"]')?.click() },
  { label: "Export Chat Transcript (Markdown)", hint: "Clipboard", run: () => document.getElementById("export-chat-btn").click() },
  { label: "Switch Theme: Aurora Glass", hint: "Theme", run: () => applyTheme("aurora") },
  { label: "Switch Theme: Midnight OLED", hint: "Theme", run: () => applyTheme("oled") },
  { label: "Switch Theme: Light Glass", hint: "Theme", run: () => applyTheme("light") },
];

function applyTheme(theme) {
  document.body.setAttribute("data-theme", theme);
  document.getElementById("theme-select").value = theme;
  localStorage.setItem("pandora-theme", theme);
  showToast(`Theme: ${theme}`);
}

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
    btn.onclick = () => {
      closeCommandPalette();
      cmd.run();
    };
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

loadState();

async function refreshHarnessesAndHandoffs() {
  if (!invoke) return;
  const hList = document.getElementById("harness-list");
  const hoList = document.getElementById("handoff-list");
  if (!hList || !hoList) return;
  try {
    const harnesses = await invoke("list_acp_harnesses");
    hList.innerHTML = "";
    (harnesses || []).forEach((item) => {
      const chip = document.createElement("span");
      chip.className = item.installed ? "m3-chip" : "m3-btn-chip";
      chip.textContent = `${item.spec.display_name} (${item.installed ? "installed" : "missing"})`;
      hList.appendChild(chip);
    });
  } catch (err) {
    hList.textContent = `Harness error: ${err}`;
  }
  try {
    const packets = await invoke("list_harness_handoffs");
    hoList.innerHTML = "";
    if (!packets || !packets.length) {
      const empty = document.createElement("div");
      empty.className = "hint";
      empty.textContent = "No harness handoff packets yet.";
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
      sub.textContent = `${p.handoff_id} • ${(p.patch_tx_ids || []).length} PatchTx linked`;
      meta.appendChild(title);
      meta.appendChild(sub);
      row.appendChild(meta);
      hoList.appendChild(row);
    });
  } catch (err) {
    hoList.textContent = `Handoff error: ${err}`;
  }
}

document.getElementById("refresh-handoffs-btn")?.addEventListener("click", refreshHarnessesAndHandoffs);
document.getElementById("create-handoff-btn")?.addEventListener("click", async () => {
  if (!invoke) return;
  const target = document.getElementById("handoff-target-select").value;
  const goalInput = document.getElementById("handoff-goal-input");
  const goal = goalInput.value.trim();
  if (!goal) {
    goalInput.focus();
    showToast("Enter a handoff goal first", true);
    return;
  }
  try {
    const pkt = await invoke("create_harness_handoff", { toHarness: target, goal });
    goalInput.value = "";
    showToast(`Created handoff ${pkt.handoff_id}`);
    await refreshHarnessesAndHandoffs();
  } catch (err) {
    showToast(`Handoff failed: ${err}`, true);
  }
});

const DOTS_BRIDGE_BASE = "http://127.0.0.1:47120";

async function bridgeJson(path, options = {}) {
  const res = await fetch(`${DOTS_BRIDGE_BASE}${path}`, {
    headers: { "Content-Type": "application/json", ...(options.headers || {}) },
    ...options,
  });
  const data = await res.json().catch(() => ({}));
  if (!res.ok) throw new Error(data.error || `HTTP ${res.status}`);
  return data;
}

function setDesktopDotsFeedback(msg, isError = false) {
  const el = document.getElementById("desktop-dots-feedback");
  if (!el) return;
  el.textContent = msg;
  el.style.color = isError ? "var(--md-sys-color-error, #ef4444)" : "var(--md-sys-color-primary, #10b981)";
}

async function refreshDesktopDotsAndPlugins() {
  const summary = document.getElementById("dots-summary-line");
  const dotsEl = document.getElementById("desktop-dots-list");
  const packsEl = document.getElementById("desktop-plugins-list");
  if (!summary || !dotsEl || !packsEl) return;
  try {
    const [dotsData, packsData, brData] = await Promise.all([
      bridgeJson("/api/dots"),
      bridgeJson("/api/plugins/verticals"),
      bridgeJson("/api/browser/status"),
    ]);
    const dots = Array.isArray(dotsData.dots) ? dotsData.dots : [];
    const packs = Array.isArray(packsData.packs) ? packsData.packs : [];
    const onCount = packs.filter((p) => p.enabled).length;
    const geckoLabel = brData.gecko_binary ? "READY" : `SOCKS5 :${brData.tor_socks_port || 9050}`;
    summary.textContent = `Dots: ${dots.length} • Packs: ${onCount}/${packs.length} on • Gecko: ${geckoLabel}`;

    dotsEl.innerHTML = "";
    if (!dots.length) {
      const empty = document.createElement("div");
      empty.className = "hint";
      empty.textContent = "No active Dots yet — spawn one above.";
      dotsEl.appendChild(empty);
    } else {
      dots.forEach((d) => {
        const row = document.createElement("div");
        row.className = "tx-row";
        const meta = document.createElement("div");
        meta.className = "tx-meta";
        const title = document.createElement("strong");
        const takeover = d.pending_takeover ? " [TAKEOVER]" : "";
        title.textContent = `${d.name || d.dot_id} [${String(d.state || "unknown").toUpperCase()}]${takeover}`;
        const sub = document.createElement("span");
        sub.className = "tx-id";
        sub.textContent = `${d.goal || ""} • ${(d.flight_log || []).length} steps`;
        meta.appendChild(title);
        meta.appendChild(sub);

        const actions = document.createElement("div");
        actions.style.display = "flex";
        actions.style.flexWrap = "wrap";
        actions.style.gap = "4px";
        const mkBtn = (label, fn) => {
          const b = document.createElement("button");
          b.type = "button";
          b.className = "m3-btn m3-btn-outlined m3-btn-sm";
          b.textContent = label;
          b.addEventListener("click", fn);
          return b;
        };
        actions.appendChild(mkBtn("Pause", async () => {
          try {
            await bridgeJson("/api/dots/pause", { method: "POST", body: JSON.stringify({ dot_id: d.dot_id, reason: "desktop pause" }) });
            setDesktopDotsFeedback(`Paused ${d.dot_id}`);
            await refreshDesktopDotsAndPlugins();
          } catch (e) { setDesktopDotsFeedback(`Pause failed: ${e.message}`, true); }
        }));
        actions.appendChild(mkBtn("Resume", async () => {
          try {
            await bridgeJson("/api/dots/resume", { method: "POST", body: JSON.stringify({ dot_id: d.dot_id }) });
            setDesktopDotsFeedback(`Resumed ${d.dot_id}`);
            await refreshDesktopDotsAndPlugins();
          } catch (e) { setDesktopDotsFeedback(`Resume failed: ${e.message}`, true); }
        }));
        actions.appendChild(mkBtn("Approve", async () => {
          try {
            await bridgeJson("/api/dots/approve", { method: "POST", body: JSON.stringify({ dot_id: d.dot_id }) });
            setDesktopDotsFeedback(`Approved ${d.dot_id}`);
            await refreshDesktopDotsAndPlugins();
          } catch (e) { setDesktopDotsFeedback(`Approve failed: ${e.message}`, true); }
        }));
        actions.appendChild(mkBtn("Verify Log", async () => {
          try {
            const v = await bridgeJson("/api/dots/verify", { method: "POST", body: JSON.stringify({ dot_id: d.dot_id }) });
            setDesktopDotsFeedback(`${d.dot_id} flight log: ${v.valid ? "VERIFIED" : "TAMPERED"} (${v.steps || 0} steps)`, !v.valid);
          } catch (e) { setDesktopDotsFeedback(`Verify failed: ${e.message}`, true); }
        }));
        row.appendChild(meta);
        row.appendChild(actions);
        dotsEl.appendChild(row);
      });
    }

    packsEl.innerHTML = "";
    packs.forEach((p) => {
      const chip = document.createElement("button");
      chip.type = "button";
      chip.className = p.enabled ? "m3-chip" : "m3-btn-chip";
      chip.textContent = `${p.display_name || p.pack_id} (${p.enabled ? "ON" : "OFF"})`;
      chip.addEventListener("click", async () => {
        try {
          await bridgeJson("/api/plugins/verticals/toggle", {
            method: "POST",
            body: JSON.stringify({ pack_id: p.pack_id, enabled: !p.enabled }),
          });
          setDesktopDotsFeedback(`${p.pack_id} ${!p.enabled ? "enabled" : "disabled"}`);
          await refreshDesktopDotsAndPlugins();
        } catch (e) { setDesktopDotsFeedback(`Toggle failed: ${e.message}`, true); }
      });
      packsEl.appendChild(chip);
    });
  } catch (err) {
    setDesktopDotsFeedback(`Dots bridge offline: ${err.message}`, true);
  }
}

document.getElementById("refresh-dots-btn")?.addEventListener("click", refreshDesktopDotsAndPlugins);
document.getElementById("desktop-dot-spawn-btn")?.addEventListener("click", async () => {
  const nameEl = document.getElementById("desktop-dot-name");
  const goalEl = document.getElementById("desktop-dot-goal");
  const name = (nameEl?.value || "").trim();
  const goal = (goalEl?.value || "").trim();
  if (!name || !goal) {
    setDesktopDotsFeedback("Enter both name and goal to spawn a Dot.", true);
    return;
  }
  try {
    const res = await bridgeJson("/api/dots/spawn", {
      method: "POST",
      body: JSON.stringify({ name, goal }),
    });
    if (nameEl) nameEl.value = "";
    if (goalEl) goalEl.value = "";
    setDesktopDotsFeedback(`Spawned ${res.dot?.dot_id || name}`);
    await refreshDesktopDotsAndPlugins();
  } catch (e) {
    setDesktopDotsFeedback(`Spawn failed: ${e.message}`, true);
  }
});

document.getElementById("desktop-browser-check-btn")?.addEventListener("click", async () => {
  const input = document.getElementById("desktop-browser-url");
  const out = document.getElementById("desktop-browser-result");
  const url = (input?.value || "").trim();
  if (!url || !out) return;
  try {
    const data = await bridgeJson("/api/browser/check-url", {
      method: "POST",
      body: JSON.stringify({ url }),
    });
    if (data.allowed && data.target) {
      const mode = data.target.is_onion_v3 ? "TOR .ONION v3 (HITL REQUIRED)" : "CLEARNET OK";
      out.textContent = `${mode} → ${data.target.canonical_url}`;
    } else {
      out.textContent = `BLOCKED: ${data.error || "invalid url"}`;
    }
  } catch (e) {
    out.textContent = `Check failed: ${e.message}`;
  }
});