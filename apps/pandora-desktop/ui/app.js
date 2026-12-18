const invoke = window.__TAURI__?.core?.invoke;
const tabOrder = ["cockpit", "console", "approvals", "settings", "legal"];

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

async function refreshStatus() {
  if (!invoke) return;
  try {
    const st = await invoke("get_pandora_status");
    document.getElementById("s-bin").textContent = st.binary_path || "Not found (install Pandora CLI)";
    document.getElementById("s-ver").textContent = st.version || "—";
    document.getElementById("s-url").textContent = st.cockpit_url;
    const dot = document.getElementById("status-dot");
    const label = document.getElementById("status-label");
    dot.className = `dot ${st.cockpit_running ? "online" : "offline"}`;
    label.textContent = st.cockpit_running ? "Cockpit Online (Local)" : "Cockpit Offline";
  } catch (err) {
    document.getElementById("status-label").textContent = String(err);
  }
}

async function refreshSnapshot() {
  if (!invoke) return;
  try {
    const snap = await invoke("fetch_cockpit_snapshot");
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
  } catch (_err) {
    document.getElementById("panels-grid").innerHTML =
      `<div class="m3-card m3-outlined">Cockpit not running yet. Click <strong>Start Cockpit</strong>.</div>`;
  }
}

async function refreshApprovals() {
  if (!invoke) return;
  const list = document.getElementById("approvals-list");
  try {
    const data = await invoke("fetch_pending_approvals");
    const items = Array.isArray(data) ? data : data.approvals || [];
    if (!items.length) {
      list.innerHTML = `<div class="m3-card m3-outlined">No pending approvals.</div>`;
      return;
    }
    list.innerHTML = "";
    items.forEach((item) => {
      const card = document.createElement("div");
      card.className = "m3-card";
      const title = document.createElement("div");
      title.textContent = `${item.id || item.approval_id} — ${item.tool || item.summary || "Effect"}`;
      const actions = document.createElement("div");
      actions.className = "approval-actions";
      const approveBtn = document.createElement("button");
      approveBtn.className = "m3-btn m3-btn-filled";
      approveBtn.type = "button";
      approveBtn.textContent = "Approve";
      approveBtn.onclick = async () => {
        await invoke("resolve_approval", { approvalId: item.id || item.approval_id, allow: true });
        await refreshApprovals();
      };
      const denyBtn = document.createElement("button");
      denyBtn.className = "m3-btn m3-btn-outlined";
      denyBtn.type = "button";
      denyBtn.textContent = "Deny";
      denyBtn.onclick = async () => {
        await invoke("resolve_approval", { approvalId: item.id || item.approval_id, allow: false });
        await refreshApprovals();
      };
      actions.appendChild(approveBtn);
      actions.appendChild(denyBtn);
      card.appendChild(title);
      card.appendChild(actions);
      list.appendChild(card);
    });
  } catch (_err) {
    list.innerHTML = `<div class="m3-card m3-outlined">Start Cockpit to view pending approvals.</div>`;
  }
}

document.getElementById("launch-cockpit-btn").addEventListener("click", async () => {
  if (!invoke) return;
  try {
    await invoke("start_cockpit", { port: 8787 });
    setTimeout(async () => {
      await refreshStatus();
      await refreshSnapshot();
    }, 1000);
  } catch (err) {
    document.getElementById("status-label").textContent = String(err);
  }
});

document.getElementById("refresh-snapshot-btn").addEventListener("click", refreshSnapshot);
document.getElementById("refresh-approvals-btn").addEventListener("click", refreshApprovals);

document.getElementById("run-task-btn").addEventListener("click", async () => {
  if (!invoke) return;
  const input = document.getElementById("task-input").value;
  const outEl = document.getElementById("task-output");
  outEl.textContent = "Running governed Pandora task…";
  try {
    const res = await invoke("run_pandora_task", { task: input });
    outEl.textContent = `[exit ${res.exit_code}]\n${res.stdout}${res.stderr ? "\n--- stderr ---\n" + res.stderr : ""}`;
  } catch (err) {
    outEl.textContent = `Error: ${err}`;
  }
});

document.getElementById("delete-data-btn").addEventListener("click", async () => {
  if (!invoke) return;
  const statusEl = document.getElementById("delete-data-status");
  if (!window.confirm("Delete all local Pandora data (sessions, caches, local logs)? This cannot be undone.")) {
    statusEl.textContent = "Deletion cancelled.";
    return;
  }
  try {
    const msg = await invoke("purge_local_data");
    statusEl.textContent = msg;
  } catch (err) {
    statusEl.textContent = `Error: ${err}`;
  }
});

async function bootApp() {
  if (!invoke) return;
  try {
    const st = await invoke("get_pandora_status");
    if (st.binary_path && !st.cockpit_running) {
      await invoke("start_cockpit", { port: 8787 });
      await new Promise((r) => setTimeout(r, 800));
    }
  } catch (_err) {}
  await refreshStatus();
  await refreshSnapshot();
  setInterval(async () => {
    await refreshStatus();
    await refreshSnapshot();
  }, 5000);
}

bootApp();
