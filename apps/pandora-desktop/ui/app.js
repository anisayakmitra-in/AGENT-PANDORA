const invoke = window.__TAURI__?.core?.invoke;
const listen = window.__TAURI__?.event?.listen;
const tabOrder = ["chat", "explorer", "cockpit", "provider", "legal"];

let currentRelDir = "";
let selectedFileRel = "";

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
  if (e.altKey && e.key >= "1" && e.key <= "5") {
    e.preventDefault();
    const target = tabOrder[Number(e.key) - 1];
    if (target) selectTab(target);
  }
});

function renderState(state) {
  document.getElementById("ws-path-input").value = state.workspace_root || "";
  document.getElementById("active-provider-pill").textContent =
    `${state.provider.protocol} / ${state.provider.model_id}`;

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

  const thread = document.getElementById("chat-thread");
  if (state.chat_history && state.chat_history.length > 0) {
    thread.innerHTML = "";
    state.chat_history.forEach((turn) => {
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
      body.textContent = turn.content;
      box.appendChild(body);
      thread.appendChild(box);
    });
    thread.scrollTop = thread.scrollHeight;
  }
}

async function loadState() {
  if (!invoke) return;
  const st = await invoke("get_app_state");
  renderState(st);
  await loadExplorer(currentRelDir);
}

async function loadExplorer(relPath) {
  if (!invoke) return;
  currentRelDir = relPath;
  document.getElementById("explorer-cwd").textContent = "/" + relPath;
  const listEl = document.getElementById("file-list");
  try {
    const entries = await invoke("list_workspace_entries", { relPath });
    listEl.innerHTML = "";
    entries.forEach((entry) => {
      const btn = document.createElement("button");
      btn.className = "file-row";
      btn.type = "button";
      btn.textContent = `${entry.is_dir ? "[DIR] " : ""}${entry.name}`;
      btn.onclick = async () => {
        if (entry.is_dir) {
          await loadExplorer(entry.rel_path);
        } else {
          selectedFileRel = entry.rel_path;
          document.getElementById("preview-filename").textContent = entry.rel_path;
          document.getElementById("ask-file-btn").disabled = false;
          const content = await invoke("read_workspace_file", { relPath: entry.rel_path });
          document.getElementById("file-preview").textContent = content;
        }
      };
      listEl.appendChild(btn);
    });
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
  try {
    const nextState = await invoke("send_chat_message", { prompt });
    renderState(nextState);
    statusLine.textContent = "In-process AgentLoop + JEPA World Model + Workspace Tools";
  } catch (err) {
    statusLine.textContent = `Error: ${err}`;
  } finally {
    btn.disabled = false;
  }
}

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
  document.getElementById("chat-thread").innerHTML = "";
});

document.getElementById("ws-set-btn").addEventListener("click", async () => {
  if (!invoke) return;
  const path = document.getElementById("ws-path-input").value;
  try {
    await invoke("set_workspace_root", { path });
    await loadExplorer("");
    await loadState();
  } catch (err) {
    document.getElementById("chat-status-line").textContent = `Workspace error: ${err}`;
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

document.getElementById("refresh-snapshot-btn").addEventListener("click", loadState);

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
    document.getElementById("active-provider-pill").textContent = `${info.protocol} / ${info.model_id}`;
    status.textContent = "Provider configured in local memory.";
  } catch (err) {
    status.textContent = `Error: ${err}`;
  }
});

document.getElementById("delete-data-btn").addEventListener("click", async () => {
  if (!invoke) return;
  const statusEl = document.getElementById("delete-data-status");
  if (!window.confirm("Delete all local Pandora data? This cannot be undone.")) return;
  try {
    statusEl.textContent = await invoke("purge_local_data");
  } catch (err) {
    statusEl.textContent = `Error: ${err}`;
  }
});

if (listen) {
  listen("chat-status", (ev) => {
    document.getElementById("chat-status-line").textContent = String(ev.payload || "");
  });
}

loadState();
