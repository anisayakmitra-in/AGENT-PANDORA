/* Pandora Studio — Interactive Controllers (CSP-safe, zero inline handlers, zero external deps) */
(function () {
  "use strict";

  const LS = {
    projects: "pandora-studio-projects",
    pins: "pandora-studio-pins",
    archived: "pandora-studio-archived",
    unreadSessions: "pandora-studio-unread-sessions",
    chatTitles: "pandora-studio-chat-titles",
    perm: "pandora-studio-perm",
    effort: "pandora-studio-effort",
    speed: "pandora-studio-speed",
    mode: "pandora-studio-mode",
    profile: "pandora-studio-profile",
    appearance: "pandora-studio-appearance",
    scheduled: "pandora-scheduled-tasks",
    prs: "pandora-studio-prs",
    comments: "pandora-studio-diff-comments",
    activity: "pandora-studio-activity-events",
    reviewState: "pandora-studio-review-state",
  };

  function readJson(key, fallback) {
    try {
      const raw = localStorage.getItem(key);
      return raw ? JSON.parse(raw) : fallback;
    } catch (_) {
      return fallback;
    }
  }

  function writeJson(key, value) {
    try {
      localStorage.setItem(key, JSON.stringify(value));
    } catch (_) {}
  }

  function el(tag, className, text) {
    const node = document.createElement(tag);
    if (className) node.className = className;
    if (text !== undefined && text !== null) node.textContent = String(text);
    return node;
  }

  function makeIcon(pathD) {
    const svg = document.createElementNS("http://www.w3.org/2000/svg", "svg");
    svg.setAttribute("viewBox", "0 0 24 24");
    svg.setAttribute("class", "sb-ic");
    svg.setAttribute("aria-hidden", "true");
    const p = document.createElementNS("http://www.w3.org/2000/svg", "path");
    p.setAttribute("d", pathD);
    svg.appendChild(p);
    return svg;
  }

  function toast(msg, opts) {
    if (typeof showToast === "function") showToast(msg, opts);
  }

  function gotoTab(name, section) {
    if (section) window.__pandoraPendingSettingsSection = section;
    if (typeof window.__pandoraSelectTab === "function") window.__pandoraSelectTab(name);
  }

  function formatRelTime(ts) {
    if (!ts) return "";
    const diff = Math.max(0, Date.now() - ts);
    const sec = Math.floor(diff / 1000);
    if (sec < 60) return "just now";
    const min = Math.floor(sec / 60);
    if (min < 60) return `${min}m ago`;
    const hr = Math.floor(min / 60);
    if (hr < 24) return `${hr}h ago`;
    const day = Math.floor(hr / 24);
    return `${day}d ago`;
  }

  function formatNextRun(item) {
    if (item.paused) return "Paused";
    const now = new Date();
    let target = new Date(now);
    const [hh, mm] = String(item.time || "08:00").split(":").map((n) => parseInt(n, 10) || 0);
    if (item.freq === "custom") {
      const mins = Math.max(15, parseInt(item.customMinutes, 10) || 60);
      return `Every ${mins} min · Next run in ~${mins} min`;
    }
    target.setHours(hh, mm, 0, 0);
    if (target <= now) target.setDate(target.getDate() + 1);
    if (item.freq === "weekday") {
      while (target.getDay() === 0 || target.getDay() === 6) target.setDate(target.getDate() + 1);
    } else if (item.freq === "weekly") {
      target.setDate(target.getDate() + (target - now < 60000 ? 7 : 0));
    }
    const hrs = Math.max(1, Math.round((target - now) / 3600000));
    const tLabel = target.toLocaleTimeString(undefined, { hour: "numeric", minute: "2-digit" });
    const fLabel = { daily: "Daily", weekday: "Weekdays", weekly: "Weekly" }[item.freq] || "Daily";
    return `${fLabel} at ${tLabel} · Next run in ${hrs} hour${hrs === 1 ? "" : "s"}`;
  }

  function logLocalActivity(entry) {
    const list = readJson(LS.activity, []);
    list.unshift({ id: `act-${Date.now()}-${Math.random().toString(36).slice(2, 6)}`, ts: Date.now(), ...entry });
    if (list.length > 60) list.length = 60;
    writeJson(LS.activity, list);
    if (document.getElementById("tab-cockpit")?.hidden) {
      const dot = document.getElementById("activity-unread");
      if (dot) dot.hidden = false;
    }
    renderActivityFeed();
  }

  /* =========================================================
     1. POPOVERS, TOP BAR PANELS, DRAWER & SIDEBAR
     ========================================================= */
  const PAGE_TITLES = {
    chat: "New Chat",
    explorer: "Explore",
    cockpit: "Activity",
    factory: "Tasks",
    review: "Review",
    history: "History",
    provider: "Settings",
    pulls: "Pull Requests",
    scheduled: "Scheduled",
    plugins: "Plugins",
  };

  function closeAllPopovers() {
    document.querySelectorAll(".popover").forEach((p) => { p.hidden = true; });
    document.querySelectorAll('[aria-expanded="true"]').forEach((b) => b.setAttribute("aria-expanded", "false"));
  }

  function togglePopover(btnId, menuId) {
    const btn = document.getElementById(btnId);
    const menu = document.getElementById(menuId);
    if (!btn || !menu) return;
    btn.addEventListener("click", (e) => {
      e.stopPropagation();
      const willOpen = menu.hidden;
      closeAllPopovers();
      menu.hidden = !willOpen;
      btn.setAttribute("aria-expanded", willOpen ? "true" : "false");
    });
  }

  togglePopover("workspace-menu-btn", "workspace-menu");
  togglePopover("topbar-more-btn", "topbar-more-menu");
  togglePopover("attach-btn", "attach-menu");
  togglePopover("perm-chip", "perm-menu");
  togglePopover("model-chip", "model-menu");

  document.addEventListener("click", (e) => {
    if (!e.target.closest?.(".popover") && !e.target.closest?.("[aria-haspopup]")) {
      closeAllPopovers();
    }
  });

  // Top Bar: Share + 3 panel toggles (Summary, Bottom Panel Terminal, Side Panel Files/Diff)
  document.getElementById("topbar-share-btn")?.addEventListener("click", async () => {
    const shareText = `Pandora Studio — ${document.getElementById("page-title")?.textContent || "Session"} (${location.hash || "#/chat"})`;
    try {
      if (navigator.clipboard?.writeText) await navigator.clipboard.writeText(shareText);
      toast("Link copied to clipboard");
    } catch (_) {
      toast("Ready to share locally");
    }
  });

  function setSummaryOpen(open) {
    const panel = document.getElementById("summary-panel");
    const btn = document.getElementById("toggle-summary-btn");
    if (panel) panel.hidden = !open;
    if (btn) btn.setAttribute("aria-pressed", open ? "true" : "false");
  }
  function setBottomPanelOpen(open) {
    const panel = document.getElementById("bottom-panel");
    const btn = document.getElementById("toggle-bottom-panel-btn");
    if (panel) panel.hidden = !open;
    if (btn) btn.setAttribute("aria-pressed", open ? "true" : "false");
    if (open) document.getElementById("bottom-term-input")?.focus();
  }
  function setSidePanelOpen(open, view) {
    const panel = document.getElementById("side-panel");
    const btn = document.getElementById("toggle-side-panel-btn");
    if (panel) panel.hidden = !open;
    if (btn) btn.setAttribute("aria-pressed", open ? "true" : "false");
    if (view) setSidePanelView(view);
    if (open) renderAllDiffs();
  }
  function setSidePanelView(view) {
    const diffPane = document.getElementById("side-panel-diff");
    const filesPane = document.getElementById("side-panel-files");
    if (diffPane) diffPane.hidden = view !== "diff";
    if (filesPane) filesPane.hidden = view !== "files";
    document.querySelectorAll("[data-side-view]").forEach((b) => {
      b.classList.toggle("active", b.dataset.sideView === view);
    });
  }

  document.getElementById("toggle-summary-btn")?.addEventListener("click", () => {
    const panel = document.getElementById("summary-panel");
    setSummaryOpen(Boolean(panel?.hidden));
  });
  document.getElementById("summary-open-review-btn")?.addEventListener("click", () => setSidePanelOpen(true, "diff"));
  document.getElementById("toggle-bottom-panel-btn")?.addEventListener("click", () => {
    const panel = document.getElementById("bottom-panel");
    setBottomPanelOpen(Boolean(panel?.hidden));
  });
  document.getElementById("bottom-panel-close-btn")?.addEventListener("click", () => setBottomPanelOpen(false));
  document.getElementById("toggle-side-panel-btn")?.addEventListener("click", () => {
    const panel = document.getElementById("side-panel");
    setSidePanelOpen(Boolean(panel?.hidden), "diff");
  });
  document.getElementById("side-panel-close-btn")?.addEventListener("click", () => setSidePanelOpen(false));
  document.getElementById("side-panel-full-review-btn")?.addEventListener("click", () => {
    setSidePanelOpen(false);
    gotoTab("review");
  });
  document.querySelectorAll("[data-side-view]").forEach((b) => {
    b.addEventListener("click", () => setSidePanelView(b.dataset.sideView || "diff"));
  });

  // Bottom terminal panel execution
  document.getElementById("bottom-term-form")?.addEventListener("submit", async (e) => {
    e.preventDefault();
    const inp = document.getElementById("bottom-term-input");
    const out = document.getElementById("bottom-term-output");
    const cmd = (inp?.value || "").trim();
    if (!cmd || !out) return;
    inp.value = "";
    const inv = window.__TAURI__?.core?.invoke;
    if (!inv) {
      out.textContent = `$ ${cmd}\n(local preview terminal)`;
      return;
    }
    out.textContent = `$ ${cmd}\nRunning…`;
    try {
      const res = await inv("run_workspace_command", { command: cmd });
      out.textContent = `$ ${cmd}\n${res}`;
    } catch (err) {
      out.textContent = `$ ${cmd}\nError: ${err}`;
    }
  });

  // Close topbar overflow menu after clicking an item inside it
  document.querySelectorAll("#topbar-more-menu .pop-item").forEach((item) => {
    item.addEventListener("click", () => closeAllPopovers());
  });

  // Mobile drawer (<900px)
  const shell = document.getElementById("app-shell");
  const scrim = document.getElementById("drawer-scrim");
  function setDrawerOpen(open) {
    if (!shell) return;
    shell.classList.toggle("drawer-open", open);
    if (scrim) scrim.hidden = !open;
  }
  document.getElementById("drawer-open-btn")?.addEventListener("click", () => setDrawerOpen(true));
  scrim?.addEventListener("click", () => setDrawerOpen(false));

  // Sidebar top actions
  document.getElementById("sb-search-btn")?.addEventListener("click", () => {
    document.getElementById("cmd-palette-btn")?.click();
  });
  document.querySelectorAll("[data-goto]").forEach((btn) => {
    btn.addEventListener("click", () => {
      closeAllPopovers();
      setDrawerOpen(false);
      gotoTab(btn.dataset.goto, btn.dataset.section || null);
    });
  });
  document.querySelectorAll('[data-action="palette"]').forEach((btn) => {
    btn.addEventListener("click", () => {
      closeAllPopovers();
      document.getElementById("cmd-palette-btn")?.click();
    });
  });

  function openCleanNewChat() {
    window.__pandoraActiveThreadEdited = false;
    setSidePanelOpen(false);
    const inp = document.getElementById("chat-input");
    if (inp) { inp.value = ""; inp.dispatchEvent(new Event("input")); }
    try { localStorage.removeItem("pandora-chat-draft"); } catch (_) {}
    gotoTab("chat");
    setDrawerOpen(false);
    const hist = window.__pandoraLastState?.chat_history || [];
    if (hist.length > 0) {
      document.getElementById("new-session-btn")?.click();
    }
    renderAllDiffs();
    inp?.focus();
  }

  document.getElementById("quick-new-chat-btn")?.addEventListener("click", () => {
    window.__pandoraActiveThreadEdited = false;
    setSidePanelOpen(false);
    const inp = document.getElementById("chat-input");
    if (inp) { inp.value = ""; inp.dispatchEvent(new Event("input")); }
    try { localStorage.removeItem("pandora-chat-draft"); } catch (_) {}
    gotoTab("chat");
    setDrawerOpen(false);
    document.getElementById("new-session-btn")?.click();
    if (!window.__TAURI__?.core?.invoke) toast("Started a fresh local chat (preview)");
    renderAllDiffs();
    inp?.focus();
  });

  document.getElementById("nav-chat")?.addEventListener("click", () => {
    openCleanNewChat();
  });

  // Projects & Recents lists
  let expandProjects = false;

  function renderSidebarLists(state) {
    const projBox = document.getElementById("sb-projects");
    const recBox = document.getElementById("sb-recents");
    if (!projBox || !recBox) return;

    const sessions = Array.isArray(state?.session_ids) ? state.session_ids : ["default"];
    const activeSession = state?.active_session || sessions[0] || "default";
    const pins = new Set(readJson(LS.pins, []));
    const archived = new Set(readJson(LS.archived, []));
    const unread = new Set(readJson(LS.unreadSessions, []));
    const titles = readJson(LS.chatTitles, {});
    const wsRoot = state?.workspace_root || document.getElementById("ws-path-input")?.value || "";

    // Remember active workspace in recent projects list
    const projects = readJson(LS.projects, []);
    if (wsRoot && !projects.includes(wsRoot)) {
      projects.unshift(wsRoot);
      if (projects.length > 6) projects.length = 6;
      writeJson(LS.projects, projects);
    }

    const visibleSessions = sessions.filter((id) => !archived.has(id));
    const ordered = visibleSessions.slice().sort((a, b) => Number(pins.has(b)) - Number(pins.has(a)));

    // Projects section (real density — concrete recent projects with path, branch & last opened time)
    projBox.innerHTML = "";
    const defaultRecentProjects = [
      { path: "/home/dev/AGENT-PANDORA", branch: "studio-rebuild-v1", lastOpened: "2h ago" },
      { path: "/home/dev/pandora-runtime", branch: "main", lastOpened: "1d ago" },
    ];
    const projList = projects.length ? projects : (wsRoot ? [wsRoot] : []);
    if (!projList.length) {
      projBox.appendChild(el("div", "sb-empty-note", "Recent projects"));
      defaultRecentProjects.forEach((proj) => {
        const base = proj.path.split(/[\\/]/).filter(Boolean).pop() || proj.path;
        const pRow = el("button", "sb-row");
        pRow.type = "button";
        pRow.title = `${proj.path} (${proj.branch})`;
        pRow.appendChild(makeIcon("M3 6a2 2 0 012-2h4l2 2h8a2 2 0 012 2v9a2 2 0 01-2 2H5a2 2 0 01-2-2V6z"));
        const col = el("span", "sb-proj-col");
        col.appendChild(el("span", "sb-row-title", base));
        col.appendChild(el("span", "sb-proj-meta", `${proj.branch} • ${proj.lastOpened}`));
        pRow.appendChild(col);
        pRow.addEventListener("click", () => {
          const inp = document.getElementById("ws-path-input");
          if (inp) inp.value = proj.path;
          document.getElementById("ws-set-btn")?.click();
          gotoTab("chat");
          setDrawerOpen(false);
        });
        projBox.appendChild(pRow);
      });
    } else {
      projList.slice(0, expandProjects ? projList.length : 3).forEach((dir, idx) => {
        const base = dir.split(/[\\/]/).filter(Boolean).pop() || dir;
        const isSelectedProj = Boolean(wsRoot) ? dir === wsRoot : idx === 0;
        const branchName = isSelectedProj ? (state?.git_branch || "studio-rebuild-v1") : "main";
        const metaText = isSelectedProj ? `${branchName} • active` : `${branchName} • 2h ago`;
        const pRow = el("button", `sb-row${isSelectedProj ? " active" : ""}`);
        pRow.type = "button";
        pRow.title = `${dir} (${branchName})`;
        pRow.appendChild(makeIcon("M3 6a2 2 0 012-2h4l2 2h8a2 2 0 012 2v9a2 2 0 01-2 2H5a2 2 0 01-2-2V6z"));
        const col = el("span", "sb-proj-col");
        col.appendChild(el("span", "sb-row-title", base));
        col.appendChild(el("span", "sb-proj-meta", metaText));
        pRow.appendChild(col);
        pRow.addEventListener("click", () => {
          const inp = document.getElementById("ws-path-input");
          if (inp) inp.value = dir;
          document.getElementById("ws-set-btn")?.click();
          gotoTab("explorer");
          setDrawerOpen(false);
        });
        projBox.appendChild(pRow);

        if (idx === 0) {
          if (!ordered.length) {
            projBox.appendChild(el("div", "sb-empty-note", "No chats"));
          } else {
            const shown = expandProjects ? ordered : ordered.slice(0, 4);
            shown.forEach((sid) => {
              const row = buildSessionRow(sid, titles[sid] || sid, sid === activeSession, pins, archived, unread, true);
              projBox.appendChild(row);
            });
            if (ordered.length > 4) {
              const more = el("button", "sb-more-btn", expandProjects ? "Show less" : `Show more (${ordered.length - 4})`);
              more.type = "button";
              more.addEventListener("click", () => {
                expandProjects = !expandProjects;
                renderSidebarLists(window.__pandoraLastState);
              });
              projBox.appendChild(more);
            }
          }
        }
      });
    }

    // Recents section
    recBox.innerHTML = "";
    if (!ordered.length) {
      recBox.appendChild(el("div", "sb-empty-note", "No chats"));
    } else {
      ordered.forEach((sid) => {
        recBox.appendChild(buildSessionRow(sid, titles[sid] || sid, sid === activeSession, pins, archived, unread, false));
      });
    }
  }

  function buildSessionRow(sid, label, isActive, pins, archived, unread, nested) {
    const row = el("div", `sb-row${nested ? " nested" : ""}${isActive ? " active" : ""}`);
    row.tabIndex = 0;
    row.setAttribute("role", "button");

    const title = el("span", "sb-row-title", label);
    row.appendChild(title);

    if (unread.has(sid) && !isActive) {
      row.appendChild(el("span", "unread-dot"));
    }

    const actions = el("span", "sb-row-actions");
    const pinBtn = el("button", `sb-act-btn${pins.has(sid) ? " pinned" : ""}`);
    pinBtn.type = "button";
    pinBtn.title = pins.has(sid) ? "Unpin" : "Pin";
    pinBtn.setAttribute("aria-label", pins.has(sid) ? "Unpin chat" : "Pin chat");
    pinBtn.appendChild(makeIcon("M12 17v5M8 3h8l-1 7 3 3v2H6v-2l3-3-1-7z"));
    pinBtn.addEventListener("click", (e) => {
      e.stopPropagation();
      const next = new Set(readJson(LS.pins, []));
      if (next.has(sid)) next.delete(sid);
      else next.add(sid);
      writeJson(LS.pins, Array.from(next));
      renderSidebarLists(window.__pandoraLastState);
    });

    const archBtn = el("button", "sb-act-btn");
    archBtn.type = "button";
    archBtn.title = "Archive";
    archBtn.setAttribute("aria-label", "Archive chat");
    archBtn.appendChild(makeIcon("M3 5h18v4H3zM5 9v10h14V9M10 13h4"));
    archBtn.addEventListener("click", (e) => {
      e.stopPropagation();
      const next = new Set(readJson(LS.archived, []));
      next.add(sid);
      writeJson(LS.archived, Array.from(next));
      renderSidebarLists(window.__pandoraLastState);
      toast(`Archived "${label}"`, {
        actionLabel: "Undo",
        onAction: () => {
          const restore = new Set(readJson(LS.archived, []));
          restore.delete(sid);
          writeJson(LS.archived, Array.from(restore));
          renderSidebarLists(window.__pandoraLastState);
        },
      });
    });

    actions.appendChild(pinBtn);
    actions.appendChild(archBtn);
    row.appendChild(actions);

    const open = () => {
      const sel = document.getElementById("session-select");
      if (sel) {
        sel.value = sid;
        sel.dispatchEvent(new Event("change"));
      }
      const u = new Set(readJson(LS.unreadSessions, []));
      if (u.delete(sid)) writeJson(LS.unreadSessions, Array.from(u));
      gotoTab("chat");
      setDrawerOpen(false);
    };
    row.addEventListener("click", open);
    row.addEventListener("keydown", (e) => {
      if (e.key === "Enter" || e.key === " ") {
        e.preventDefault();
        open();
      }
    });
    return row;
  }

  /* =========================================================
     2. COMPOSER CONTROLS (MODE, PERM, MODEL/EFFORT/SPEED, ATTACH, VOICE, ESC ESC)
     ========================================================= */
  function syncMode(mode) {
    document.querySelectorAll("[data-mode]").forEach((b) => {
      const active = b.dataset.mode === mode;
      b.classList.toggle("active", active);
      b.setAttribute("aria-pressed", active ? "true" : "false");
    });
    const note = document.getElementById("composer-mode-note");
    if (note) note.textContent = mode === "worktree" ? "Worktree (local preview)" : "Local";
    try { localStorage.setItem(LS.mode, mode); } catch (_) {}
  }
  const savedMode = localStorage.getItem(LS.mode);
  if (savedMode === "worktree" || savedMode === "local") syncMode(savedMode);
  document.querySelectorAll("[data-mode]").forEach((btn) => {
    btn.addEventListener("click", () => {
      if (btn.disabled) return;
      syncMode(btn.dataset.mode);
    });
  });

  function syncPerm(perm) {
    const label = document.getElementById("perm-label");
    const chip = document.getElementById("perm-chip");
    if (label) label.textContent = perm;
    if (chip) chip.classList.toggle("perm-full", perm === "Full access");
    document.querySelectorAll("#perm-menu [data-perm]").forEach((b) => {
      b.setAttribute("aria-checked", b.dataset.perm === perm ? "true" : "false");
    });
    try { localStorage.setItem(LS.perm, perm); } catch (_) {}
  }
  syncPerm(localStorage.getItem(LS.perm) || "Ask for approval");
  document.querySelectorAll("#perm-menu [data-perm]").forEach((btn) => {
    btn.addEventListener("click", () => {
      syncPerm(btn.dataset.perm);
      closeAllPopovers();
      toast(`Permissions: ${btn.dataset.perm}`);
    });
  });

  function syncModelPrefs() {
    const effort = localStorage.getItem(LS.effort) || "Medium";
    const speed = localStorage.getItem(LS.speed) || "Standard";
    const elLbl = document.getElementById("effort-label");
    if (elLbl) elLbl.textContent = effort;
    document.querySelectorAll('[data-pref="effort"] .pop-item').forEach((b) => {
      b.classList.toggle("active", b.dataset.val === effort);
    });
    document.querySelectorAll('[data-pref="speed"] .pop-item').forEach((b) => {
      b.classList.toggle("active", b.dataset.val === speed);
    });
  }
  syncModelPrefs();
  document.querySelectorAll("#model-menu [data-pref] .pop-item").forEach((btn) => {
    btn.addEventListener("click", () => {
      const pref = btn.closest("[data-pref]")?.dataset.pref;
      if (pref === "effort") localStorage.setItem(LS.effort, btn.dataset.val);
      if (pref === "speed") localStorage.setItem(LS.speed, btn.dataset.val);
      syncModelPrefs();
      toast(`${pref === "effort" ? "Effort" : "Speed"}: ${btn.dataset.val}`);
    });
  });
  document.getElementById("model-option")?.addEventListener("click", () => {
    closeAllPopovers();
    gotoTab("provider", "models");
  });

  // Attach menu (all 7 items)
  document.querySelectorAll("#attach-menu [data-attach]").forEach((btn) => {
    btn.addEventListener("click", () => {
      const kind = btn.dataset.attach;
      const input = document.getElementById("chat-input");
      closeAllPopovers();
      if (kind === "files") gotoTab("explorer");
      else if (kind === "project") document.getElementById("ws-path-input")?.focus();
      else if (kind === "plugins") gotoTab("plugins");
      else if (kind === "skill") { gotoTab("history"); document.getElementById("handoff-goal-input")?.focus(); }
      else if (kind === "goal" && input) {
        if (!input.value.startsWith("/goal ")) input.value = `/goal ${input.value}`;
        input.focus();
      } else if (kind === "plan" && input) {
        if (!input.value.startsWith("Plan first: ")) input.value = `Plan first: ${input.value}`;
        input.focus();
      } else {
        toast("App attachment is not available in this local build");
      }
    });
  });

  // Voice / dictation (graceful fallback without external APIs)
  function startVoiceInput(targetInput) {
    const SpeechRec = window.SpeechRecognition || window.webkitSpeechRecognition;
    if (!SpeechRec) {
      toast("Voice input is not supported in this webview");
      return;
    }
    try {
      const rec = new SpeechRec();
      rec.lang = "en-US";
      rec.interimResults = false;
      rec.onresult = (ev) => {
        const text = ev.results?.[0]?.[0]?.transcript || "";
        if (text && targetInput) {
          targetInput.value = targetInput.value ? `${targetInput.value} ${text}` : text;
          targetInput.dispatchEvent(new Event("input"));
          targetInput.focus();
        }
      };
      rec.onerror = () => toast("Voice capture unavailable", true);
      rec.start();
      toast("Listening…");
    } catch (_) {
      toast("Voice input unavailable", true);
    }
  }
  document.getElementById("voice-btn")?.addEventListener("click", () => startVoiceInput(document.getElementById("chat-input")));
  document.getElementById("mic-btn")?.addEventListener("click", () => startVoiceInput(document.getElementById("chat-input")));

  // Esc (close popovers/drawer) & Esc Esc (edit last prompt)
  let lastEscTs = 0;
  document.addEventListener("keydown", (e) => {
    if (e.key !== "Escape") return;
    if (document.querySelector("dialog[open]")) return;
    const anyPop = Array.from(document.querySelectorAll(".popover")).some((p) => !p.hidden);
    if (anyPop) {
      closeAllPopovers();
      return;
    }
    if (shell?.classList.contains("drawer-open")) {
      setDrawerOpen(false);
      return;
    }
    if (window.innerWidth < 900 && !document.getElementById("side-panel")?.hidden) {
      setSidePanelOpen(false);
      return;
    }
    const now = Date.now();
    if (now - lastEscTs < 600) {
      lastEscTs = 0;
      const lastPrompt = window.__pandoraLastUserPrompt;
      const input = document.getElementById("chat-input");
      if (lastPrompt && input) {
        gotoTab("chat");
        input.value = lastPrompt;
        input.dispatchEvent(new Event("input"));
        input.focus();
        toast("Loaded last prompt for editing");
      }
    } else {
      lastEscTs = now;
    }
  });

  /* =========================================================
     3. DIFF PARSER, SUMMARY CARD, HOVER PREVIEW, INLINE COMMENTS & REVIEW PANE
     ========================================================= */
  let currentDiffScope = "all";
  let showAllSummaryFiles = false;
  let activeReviewFile = null;

  function parseUnifiedDiff(statusLines, diffText) {
    const files = [];
    const lines = String(diffText || "").split("\n");
    let cur = null;
    let curHunk = null;
    let oldLine = 0;
    let newLine = 0;

    for (const raw of lines) {
      if (raw.startsWith("diff --git ")) {
        const m = raw.match(/ b\/(.+)$/);
        const path = m ? m[1] : raw.slice(11);
        const parts = path.split("/");
        const basename = parts.pop() || path;
        cur = { path, dir: parts.length ? `${parts.join("/")}/` : "", basename, added: 0, removed: 0, hunks: [] };
        files.push(cur);
        curHunk = null;
      } else if (raw.startsWith("+++ b/") && !cur) {
        const path = raw.slice(6);
        const parts = path.split("/");
        const basename = parts.pop() || path;
        cur = { path, dir: parts.length ? `${parts.join("/")}/` : "", basename, added: 0, removed: 0, hunks: [] };
        files.push(cur);
      } else if (raw.startsWith("@@")) {
        if (!cur) {
          cur = { path: "changes.diff", dir: "", basename: "changes.diff", added: 0, removed: 0, hunks: [] };
          files.push(cur);
        }
        const m = raw.match(/@@ -(\d+)(?:,\d+)? \+(\d+)(?:,\d+)? @@/);
        oldLine = m ? parseInt(m[1], 10) : 1;
        newLine = m ? parseInt(m[2], 10) : 1;
        // Strip trailing git function context so function signatures are never duplicated above the hunk body
        curHunk = { header: m ? m[0] : raw.split("@@").slice(0, 2).join("@@") + "@@", lines: [] };
        cur.hunks.push(curHunk);
      } else if (curHunk) {
        if (raw.startsWith("+") && !raw.startsWith("+++")) {
          cur.added += 1;
          curHunk.lines.push({ type: "add", lineNum: newLine++, text: raw.slice(1), raw });
        } else if (raw.startsWith("-") && !raw.startsWith("---")) {
          cur.removed += 1;
          curHunk.lines.push({ type: "del", lineNum: oldLine++, text: raw.slice(1), raw });
        } else if (raw.startsWith(" ")) {
          const text = raw.slice(1);
          const prev = curHunk.lines[curHunk.lines.length - 1];
          if (!(prev && prev.type === "ctx" && prev.text === text && text.trim().startsWith("pub fn "))) {
            curHunk.lines.push({ type: "ctx", lineNum: newLine++, text, raw });
          }
          oldLine += 1;
        }
      }
    }

    if (!files.length && Array.isArray(statusLines) && statusLines.length) {
      statusLines.forEach((s) => {
        const path = String(s).trim().replace(/^[A-Z?]+\s+/, "");
        if (!path) return;
        const parts = path.split("/");
        const basename = parts.pop() || path;
        files.push({ path, dir: parts.length ? `${parts.join("/")}/` : "", basename, added: 0, removed: 0, hunks: [] });
      });
    }
    return files;
  }

  function showHoverPreview(targetEl, file) {
    const pop = document.getElementById("diff-preview-popover");
    if (!pop) return;
    pop.innerHTML = "";
    const head = el("div", "diff-preview-head");
    head.appendChild(el("span", "", file.path));
    const stats = el("span", "");
    stats.appendChild(el("span", "stat-add", `+${file.added}`));
    stats.appendChild(document.createTextNode(" "));
    stats.appendChild(el("span", "stat-del", `-${file.removed}`));
    head.appendChild(stats);
    pop.appendChild(head);

    const body = el("div", "diff-preview-body");
    const flatLines = [];
    file.hunks.forEach((h) => h.lines.forEach((l) => flatLines.push(l)));
    if (!flatLines.length) {
      body.appendChild(el("div", "diff-line-row ctx", "No line diff preview available."));
    } else {
      flatLines.slice(0, 12).forEach((l) => {
        const r = el("div", `diff-line-row ${l.type}`);
        r.appendChild(el("span", "", l.type === "add" ? "+" : l.type === "del" ? "-" : " "));
        r.appendChild(el("span", "diff-line-num", l.lineNum || ""));
        r.appendChild(el("pre", "", l.text));
        body.appendChild(r);
      });
    }
    pop.appendChild(body);
    pop.hidden = false;
    const rect = targetEl.getBoundingClientRect();
    const top = Math.min(window.innerHeight - 280, Math.max(12, rect.bottom + 6));
    const left = Math.min(window.innerWidth - 540, Math.max(12, rect.left));
    pop.style.top = `${top}px`;
    pop.style.left = `${left}px`;
  }

  function hideHoverPreview() {
    const pop = document.getElementById("diff-preview-popover");
    if (pop) pop.hidden = true;
  }

  function getScopedFiles() {
    const snap = window.__pandoraLastDiff || { status_lines: [], diff_text: "" };
    let files = parseUnifiedDiff(snap.status_lines || [], snap.diff_text || "");
    if (currentDiffScope === "last_turn") {
      const txs = window.__pandoraLastTx || [];
      const latest = txs.find((t) => t.status === "applied") || txs[0];
      if (latest && Array.isArray(latest.files_changed) && latest.files_changed.length) {
        const set = new Set(latest.files_changed.map((p) => String(p).replace(/^\.\//, "")));
        const filtered = files.filter((f) => set.has(f.path));
        if (filtered.length) files = filtered;
      }
    }
    return files;
  }

  async function undoLatestCheckpoint() {
    const txs = window.__pandoraLastTx || [];
    const latest = txs.find((t) => t.status === "applied");
    if (!latest) {
      toast("No saved checkpoint to undo yet");
      return;
    }
    const invoke = window.__TAURI__?.core?.invoke;
    if (!invoke) {
      toast(`Undo requested for ${latest.tx_id} (local preview)`);
      return;
    }
    try {
      await invoke("rollback_patch_transaction", { txId: latest.tx_id });
      toast(`Undone ${latest.tx_id}`);
      if (window.__pandoraRefreshPatchTx) await window.__pandoraRefreshPatchTx();
      if (window.__pandoraRefreshGitDiff) await window.__pandoraRefreshGitDiff();
    } catch (err) {
      toast(`Undo failed: ${err}`, true);
    }
  }

  function renderDiffSummaryCard(container, files, compact) {
    if (!container) return;
    container.innerHTML = "";
    if (!files.length) {
      if (!compact) {
        container.appendChild(el("div", "diff-summary-head", "No workspace changes yet"));
      }
      return;
    }

    const totalAdd = files.reduce((s, f) => s + f.added, 0);
    const totalDel = files.reduce((s, f) => s + f.removed, 0);
    const card = compact ? el("div", "diff-summary-card") : container;

    const head = el("div", "diff-summary-head");
    const meta = el("div", "diff-summary-meta");
    meta.appendChild(el("span", "diff-summary-title", `Edited ${files.length} file${files.length === 1 ? "" : "s"}`));
    meta.appendChild(el("span", "stat-add", `+${totalAdd}`));
    meta.appendChild(el("span", "stat-del", `-${totalDel}`));
    head.appendChild(meta);

    const actions = el("div", "header-actions");
    const undoBtn = el("button", "m3-btn m3-btn-ghost m3-btn-sm", "Undo");
    undoBtn.type = "button";
    undoBtn.addEventListener("click", undoLatestCheckpoint);
    actions.appendChild(undoBtn);

    const reviewBtn = el("button", "m3-btn m3-btn-outlined m3-btn-sm", "Review");
    reviewBtn.type = "button";
    reviewBtn.addEventListener("click", () => {
      if (compact) setSidePanelOpen(true, "diff");
      else gotoTab("review");
    });
    actions.appendChild(reviewBtn);
    head.appendChild(actions);
    card.appendChild(head);

    const list = el("div", "review-files");
    const limit = showAllSummaryFiles ? files.length : (compact ? 3 : 5);
    files.slice(0, limit).forEach((f) => {
      const row = el("button", "diff-file-row");
      row.type = "button";
      row.title = f.path;
      const pathWrap = el("span", "diff-file-row-path");
      pathWrap.appendChild(el("span", "diff-file-base", f.basename));
      if (f.dir) pathWrap.appendChild(el("span", "diff-file-dir", f.dir.replace(/\/$/, "")));
      row.appendChild(pathWrap);

      const right = el("span", "diff-file-right");
      right.appendChild(el("span", "stat-add", `+${f.added}`));
      right.appendChild(el("span", "stat-del", `-${f.removed}`));
      row.appendChild(right);

      row.addEventListener("mouseenter", () => showHoverPreview(row, f));
      row.addEventListener("focus", () => showHoverPreview(row, f));
      row.addEventListener("mouseleave", hideHoverPreview);
      row.addEventListener("blur", hideHoverPreview);
      row.addEventListener("click", () => {
        hideHoverPreview();
        activeReviewFile = f.path;
        if (compact) {
          setSidePanelOpen(true, "diff");
        } else {
          gotoTab("review");
          renderAllDiffs();
        }
      });
      list.appendChild(row);
    });
    card.appendChild(list);

    if (files.length > limit || showAllSummaryFiles) {
      const hiddenCount = Math.max(0, files.length - limit);
      const moreBtn = el(
        "button",
        "diff-show-more",
        showAllSummaryFiles ? "Show fewer files" : `Show ${hiddenCount} more file${hiddenCount === 1 ? "" : "s"}`,
      );
      moreBtn.type = "button";
      moreBtn.addEventListener("click", () => {
        showAllSummaryFiles = !showAllSummaryFiles;
        renderAllDiffs();
      });
      card.appendChild(moreBtn);
    }

    if (compact) container.appendChild(card);
  }

  function renderReviewInspector(container, files, scopeKey) {
    if (!container) return;
    container.innerHTML = "";
    if (!files.length) {
      container.appendChild(el("div", "empty-state", "No diff changes to review."));
      return;
    }

    const revState = readJson(LS.reviewState, {});
    const stagedFiles = new Set(revState.stagedFiles || []);
    const stagedHunks = new Set(revState.stagedHunks || []);
    const reverted = new Set(revState.reverted || []);

    files.forEach((f) => {
      if (reverted.has(f.path)) return;
      const block = el("div", "review-file-block");
      if (activeReviewFile === f.path) block.setAttribute("data-active", "true");

      // Single clean file header: "src/ui/sidebar.rs +3 -1" (full path tooltip, no gap around slash) + Stage / Revert file
      const fHead = el("div", "review-file-block-head");
      const title = el("span", "diff-file-path");
      title.title = f.path;
      const nameSpan = el("span", "mono diff-file-full");
      if (f.dir) nameSpan.appendChild(el("span", "diff-file-dir", f.dir));
      nameSpan.appendChild(el("span", "diff-file-base", f.basename));
      title.appendChild(nameSpan);
      title.appendChild(el("span", "stat-add", `+${f.added}`));
      title.appendChild(el("span", "stat-del", `-${f.removed}`));
      if (stagedFiles.has(f.path)) title.appendChild(el("span", "staged-badge", "Staged"));
      fHead.appendChild(title);

      const fAct = el("div", "header-actions");
      const stBtn = el("button", "m3-btn m3-btn-outlined m3-btn-xs", stagedFiles.has(f.path) ? "Unstage" : "Stage");
      stBtn.type = "button";
      stBtn.addEventListener("click", () => {
        const cur = readJson(LS.reviewState, {});
        const set = new Set(cur.stagedFiles || []);
        if (set.has(f.path)) set.delete(f.path);
        else set.add(f.path);
        cur.stagedFiles = Array.from(set);
        writeJson(LS.reviewState, cur);
        renderAllDiffs();
      });
      fAct.appendChild(stBtn);

      const rvBtn = el("button", "m3-btn m3-btn-ghost m3-btn-xs", "Revert file");
      rvBtn.type = "button";
      rvBtn.addEventListener("click", async () => {
        const matchingTx = (window.__pandoraLastTx || []).find(
          (t) => t.status === "applied" && (t.files_changed || []).some((p) => String(p).includes(f.path)),
        );
        if (matchingTx && window.__TAURI__?.core?.invoke) {
          await undoLatestCheckpoint();
          return;
        }
        const cur = readJson(LS.reviewState, {});
        const set = new Set(cur.reverted || []);
        set.add(f.path);
        cur.reverted = Array.from(set);
        writeJson(LS.reviewState, cur);
        toast(`Marked ${f.basename} reverted in review view (local only)`);
        renderAllDiffs();
      });
      fAct.appendChild(rvBtn);
      fHead.appendChild(fAct);
      block.appendChild(fHead);

      f.hunks.forEach((h, hIdx) => {
        const hKey = `${scopeKey}:${f.path}#${hIdx}`;
        if (reverted.has(hKey)) return;
        const hHead = el("div", "hunk-head");
        hHead.appendChild(el("span", "", h.header));
        const hAct = el("div", "header-actions");
        const hsBtn = el("button", "m3-btn m3-btn-outlined m3-btn-xs", stagedHunks.has(hKey) ? "Unstage hunk" : "Stage hunk");
        hsBtn.type = "button";
        hsBtn.addEventListener("click", () => {
          const cur = readJson(LS.reviewState, {});
          const set = new Set(cur.stagedHunks || []);
          if (set.has(hKey)) set.delete(hKey);
          else set.add(hKey);
          cur.stagedHunks = Array.from(set);
          writeJson(LS.reviewState, cur);
          renderAllDiffs();
        });
        const hrBtn = el("button", "m3-btn m3-btn-ghost m3-btn-xs", "Revert hunk");
        hrBtn.type = "button";
        hrBtn.addEventListener("click", () => {
          const cur = readJson(LS.reviewState, {});
          const set = new Set(cur.reverted || []);
          set.add(hKey);
          cur.reverted = Array.from(set);
          writeJson(LS.reviewState, cur);
          toast("Hunk hidden in local review view (undo checkpoint for disk revert)");
          renderAllDiffs();
        });
        hAct.appendChild(hsBtn);
        hAct.appendChild(hrBtn);
        hHead.appendChild(hAct);
        block.appendChild(hHead);

        h.lines.forEach((l, lIdx) => {
          const cKey = `${scopeKey}:${f.path}:${hIdx}:${l.lineNum}:${lIdx}`;
          const row = el("div", `diff-line-row ${l.type}`);
          const plusBtn = el("button", "diff-add-comment-btn", "+");
          plusBtn.type = "button";
          plusBtn.title = "Add inline comment";
          plusBtn.setAttribute("aria-label", `Comment on line ${l.lineNum}`);
          row.appendChild(plusBtn);
          row.appendChild(el("span", "diff-line-num", l.lineNum || ""));
          row.appendChild(el("pre", "", `${l.type === "add" ? "+" : l.type === "del" ? "-" : " "}${l.text}`));
          block.appendChild(row);

          const commentHost = el("div", "");
          const renderLineComments = () => {
            commentHost.innerHTML = "";
            const store = readJson(LS.comments, {});
            (store[cKey] || []).forEach((c, cIdx) => {
              const item = el("div", "inline-comment-item");
              item.appendChild(el("span", "", `Line ${l.lineNum}: ${c.text}`));
              const del = el("button", "m3-btn m3-btn-ghost m3-btn-xs", "Delete");
              del.type = "button";
              del.addEventListener("click", () => {
                const s = readJson(LS.comments, {});
                s[cKey] = (s[cKey] || []).filter((_, i) => i !== cIdx);
                writeJson(LS.comments, s);
                renderLineComments();
              });
              item.appendChild(del);
              commentHost.appendChild(item);
            });
          };
          renderLineComments();
          block.appendChild(commentHost);

          plusBtn.addEventListener("click", () => {
            if (commentHost.querySelector(".inline-comment-box")) return;
            const form = el("form", "inline-comment-box");
            const inp = el("input", "pill-search");
            inp.type = "text";
            inp.placeholder = `Comment on ${f.basename}:${l.lineNum}`;
            const save = el("button", "m3-btn m3-btn-outlined m3-btn-xs", "Post");
            save.type = "submit";
            const cancel = el("button", "m3-btn m3-btn-ghost m3-btn-xs", "Cancel");
            cancel.type = "button";
            cancel.addEventListener("click", renderLineComments);
            form.addEventListener("submit", (ev) => {
              ev.preventDefault();
              const txt = inp.value.trim();
              if (!txt) return;
              const s = readJson(LS.comments, {});
              s[cKey] = s[cKey] || [];
              s[cKey].push({ text: txt, ts: Date.now() });
              writeJson(LS.comments, s);
              logLocalActivity({
                group: "today",
                status: "ok",
                title: `Comment on ${f.basename}:${l.lineNum}`,
                project: f.path,
                detail: txt,
              });
              toast("Comment added");
              renderLineComments();
            });
            form.appendChild(inp);
            form.appendChild(save);
            form.appendChild(cancel);
            commentHost.appendChild(form);
            inp.focus();
          });
        });
      });

      container.appendChild(block);
    });

    if (!container.children.length) {
      container.appendChild(el("div", "hint", "All changes hidden or reverted in local review view."));
    }
  }

  function renderSidePanelFiles(files) {
    const host = document.getElementById("side-panel-files");
    if (!host) return;
    host.innerHTML = "";
    if (!files.length) {
      host.appendChild(el("div", "hint", "No changed files in workspace."));
      return;
    }
    files.forEach((f) => {
      const row = el("button", "diff-file-row");
      row.type = "button";
      row.title = f.path;
      const pathWrap = el("span", "diff-file-row-path");
      pathWrap.appendChild(el("span", "diff-file-base", f.basename));
      if (f.dir) pathWrap.appendChild(el("span", "diff-file-dir", f.dir.replace(/\/$/, "")));
      row.appendChild(pathWrap);
      const right = el("span", "diff-file-right");
      right.appendChild(el("span", "stat-add", `+${f.added}`));
      right.appendChild(el("span", "stat-del", `-${f.removed}`));
      row.appendChild(right);
      row.addEventListener("click", () => {
        activeReviewFile = f.path;
        setSidePanelView("diff");
        renderAllDiffs();
      });
      host.appendChild(row);
    });
  }

  function renderSummaryStrip(files) {
    const slot = document.getElementById("summary-strip-content");
    if (!slot) return;
    slot.innerHTML = "";
    const ws = window.__pandoraLastState?.workspace_root || "Local workspace";
    if (!files.length) {
      slot.textContent = `${ws} · Working tree clean`;
      return;
    }
    const add = files.reduce((s, f) => s + f.added, 0);
    const del = files.reduce((s, f) => s + f.removed, 0);
    slot.appendChild(el("span", "", `${ws} · Edited ${files.length} file${files.length === 1 ? "" : "s"}`));
    slot.appendChild(el("span", "stat-add", `+${add}`));
    slot.appendChild(el("span", "stat-del", `-${del}`));
  }

  function renderAllDiffs() {
    const files = getScopedFiles();
    const history = window.__pandoraLastState?.chat_history || [];
    const showInlineEditedCard = history.length > 0 && Boolean(window.__pandoraActiveThreadEdited) && files.length > 0;
    const chatSlot = document.getElementById("chat-diff-summary-slot");
    if (chatSlot) {
      if (showInlineEditedCard) {
        chatSlot.hidden = false;
        renderDiffSummaryCard(chatSlot, files, true);
      } else {
        chatSlot.innerHTML = "";
        chatSlot.hidden = true;
      }
    }
    renderDiffSummaryCard(document.getElementById("review-summary-card"), files, false);
    renderReviewInspector(document.getElementById("review-diff-inspector"), files, "main");
    const sideDiff = document.getElementById("side-panel-diff");
    if (sideDiff) {
      sideDiff.innerHTML = "";
      if (files.length) {
        const sumHost = el("div", "");
        renderDiffSummaryCard(sumHost, files, true);
        sideDiff.appendChild(sumHost);
      }
      const inspHost = el("div", "");
      renderReviewInspector(inspHost, files, "main");
      sideDiff.appendChild(inspHost);
    }
    renderSidePanelFiles(files);
    renderSummaryStrip(files);
    refreshReviewIntegrityStrip();
  }

  let integrityInFlight = false;
  let integrityFilter = "all";
  let integrityLayerFilter = null;
  let lastIntegrityReport = null;

  function renderReviewIntegrityStrip(report) {
    const strip = document.getElementById("review-integrity-strip");
    if (!strip || !report || typeof report.total_modules !== "number") return;
    lastIntegrityReport = report;
    strip.hidden = false;
    strip.innerHTML = "";

    const scoreVal = Math.max(0, Math.min(1000, Number(report.panoptes_score ?? 1000)));
    const head = el("div", "review-integrity-head");
    const left = el("div", "review-gauge-wrap");

    const svgNs = "http://www.w3.org/2000/svg";
    const gauge = document.createElementNS(svgNs, "svg");
    gauge.setAttribute("viewBox", "0 0 36 36");
    gauge.setAttribute("class", "panoptes-gauge");
    gauge.setAttribute("aria-hidden", "true");
    const r = 15;
    const circ = 2 * Math.PI * r;
    const track = document.createElementNS(svgNs, "circle");
    track.setAttribute("cx", "18");
    track.setAttribute("cy", "18");
    track.setAttribute("r", String(r));
    track.setAttribute("class", "panoptes-gauge-track");
    const arc = document.createElementNS(svgNs, "circle");
    arc.setAttribute("cx", "18");
    arc.setAttribute("cy", "18");
    arc.setAttribute("r", String(r));
    const arcState = (report.blocked ?? 0) > 0 ? " is-block" : (report.warned ?? 0) > 0 ? " is-warn" : "";
    arc.setAttribute("class", `panoptes-gauge-arc${arcState}`);
    arc.setAttribute("stroke-dasharray", circ.toFixed(2));
    arc.setAttribute("stroke-dashoffset", (circ * (1 - scoreVal / 1000)).toFixed(2));
    gauge.appendChild(track);
    gauge.appendChild(arc);

    const scoreCol = el("div", "review-integrity-left");
    scoreCol.appendChild(el("span", "review-integrity-score", `PANOPTES: ${scoreVal}/1000`));
    scoreCol.appendChild(
      el(
        "span",
        "review-integrity-meta",
        `${report.passed ?? 0} passed · ${report.warned ?? 0} warnings · ${report.blocked ?? 0} blocking`
      )
    );
    left.appendChild(gauge);
    left.appendChild(scoreCol);

    const right = el("div", "review-integrity-actions");
    const copyMdBtn = el("button", "m3-btn m3-btn-ghost m3-btn-xs", "Copy MD");
    copyMdBtn.type = "button";
    copyMdBtn.setAttribute("aria-label", "Copy PANOPTIKON Markdown report");
    copyMdBtn.addEventListener("click", async () => {
      try {
        const exp = await callPanoptikonApi("get_panoptikon_exports", {}, "/api/panoptikon/exports");
        if (navigator.clipboard?.writeText && exp?.markdown) {
          await navigator.clipboard.writeText(exp.markdown);
          toast("Copied PANOPTIKON Markdown report");
        }
      } catch (err) {
        toast(String(err?.message || err || "Export failed"));
      }
    });
    const dlSvgBtn = el("button", "m3-btn m3-btn-ghost m3-btn-xs", "SVG");
    dlSvgBtn.type = "button";
    dlSvgBtn.setAttribute("aria-label", "Download PANOPTIKON SVG badge");
    dlSvgBtn.addEventListener("click", async () => {
      try {
        const exp = await callPanoptikonApi("get_panoptikon_exports", {}, "/api/panoptikon/exports");
        if (exp?.svg) {
          const blob = new Blob([exp.svg], { type: "image/svg+xml" });
          const url = URL.createObjectURL(blob);
          const a = document.createElement("a");
          a.href = url;
          a.download = "panoptikon-badge.svg";
          a.click();
          URL.revokeObjectURL(url);
          toast("Downloaded panoptikon-badge.svg");
        }
      } catch (err) {
        toast(String(err?.message || err || "SVG export failed"));
      }
    });
    const rerunBtn = el("button", "m3-btn m3-btn-ghost m3-btn-xs", "Re-run");
    rerunBtn.type = "button";
    rerunBtn.addEventListener("click", () => refreshReviewIntegrityStrip(true));
    right.appendChild(copyMdBtn);
    right.appendChild(dlSvgBtn);
    right.appendChild(rerunBtn);
    head.appendChild(left);
    head.appendChild(right);
    strip.appendChild(head);

    if (Array.isArray(report.layers) && report.layers.length) {
      const matrix = el("div", "review-layer-matrix");
      report.layers.forEach((ls) => {
        const stateCls = ls.blocked > 0 ? "is-block" : ls.warned > 0 ? "is-warn" : "is-ok";
        const isActive = integrityLayerFilter === ls.label;
        const tile = el("button", `review-layer-tile ${stateCls}${isActive ? " active" : ""}`);
        tile.type = "button";
        tile.title = `${ls.label}: ${ls.passed}/${ls.total} passed (min ${ls.min_score}/1000)`;
        tile.addEventListener("click", () => {
          integrityLayerFilter = integrityLayerFilter === ls.label ? null : ls.label;
          renderReviewIntegrityStrip(lastIntegrityReport);
        });
        const tHead = el("div", "review-layer-tile-head");
        tHead.appendChild(el("span", "", ls.label));
        tHead.appendChild(el("span", "review-layer-dot"));
        tile.appendChild(tHead);
        tile.appendChild(
          el("div", "review-layer-tile-meta", `${ls.passed}/${ls.total} ok · min ${ls.min_score}`)
        );
        matrix.appendChild(tile);
      });
      strip.appendChild(matrix);
    }

    const findings = [];
    (report.verdicts || []).forEach((v) => {
      if (integrityLayerFilter && v.layer !== integrityLayerFilter) return;
      (v.findings || []).forEach((f) => {
        findings.push({
          module: v.name,
          severity: f.severity,
          message: f.message,
          recommendation: f.recommendation || "",
        });
      });
    });

    if (findings.length) {
      const filterRow = el("div", "review-integrity-filters");
      if (integrityLayerFilter) {
        const clr = el("button", "review-int-filter active", `Layer: ${integrityLayerFilter} ×`);
        clr.type = "button";
        clr.addEventListener("click", () => {
          integrityLayerFilter = null;
          renderReviewIntegrityStrip(lastIntegrityReport);
        });
        filterRow.appendChild(clr);
      }
      [
        ["all", `All (${findings.length})`],
        ["block", `Blocking (${findings.filter((f) => f.severity === "critical").length})`],
        ["warn", `Warnings (${findings.filter((f) => f.severity === "high" || f.severity === "warn").length})`],
      ].forEach(([key, label]) => {
        const b = el("button", `review-int-filter${integrityFilter === key ? " active" : ""}`, label);
        b.type = "button";
        b.addEventListener("click", () => {
          integrityFilter = key;
          renderReviewIntegrityStrip(lastIntegrityReport);
        });
        filterRow.appendChild(b);
      });
      strip.appendChild(filterRow);

      const shown = findings.filter((item) => {
        if (integrityFilter === "block") return item.severity === "critical";
        if (integrityFilter === "warn") return item.severity === "high" || item.severity === "warn";
        return true;
      });
      const list = el("div", "review-integrity-findings");
      shown.slice(0, 8).forEach((item) => {
        const sevClass =
          item.severity === "critical"
            ? " is-block"
            : item.severity === "high" || item.severity === "warn"
              ? " is-warn"
              : "";
        const row = el("div", `review-integrity-item${sevClass}`, `• ${item.message}`);
        if (item.recommendation) row.title = item.recommendation;
        list.appendChild(row);
      });
      strip.appendChild(list);
    }
  }

  async function refreshReviewIntegrityStrip(force) {
    const strip = document.getElementById("review-integrity-strip");
    if (!strip || (integrityInFlight && !force)) return;
    integrityInFlight = true;
    try {
      const report = await callPanoptikonApi("get_panoptikon_scan", {}, "/api/panoptikon/scan");
      renderReviewIntegrityStrip(report);
    } catch (err) {
      if (window.__TAURI__?.core?.invoke) {
        strip.hidden = false;
        strip.textContent = `Integrity check error: ${err?.message || err || "unavailable"}`;
      }
    } finally {
      integrityInFlight = false;
    }
  }

  document.querySelectorAll("[data-diff-scope]").forEach((btn) => {
    btn.addEventListener("click", () => {
      currentDiffScope = btn.dataset.diffScope || "all";
      document.querySelectorAll("[data-diff-scope]").forEach((b) => b.classList.toggle("active", b === btn));
      renderAllDiffs();
    });
  });
  document.getElementById("stage-all-btn")?.addEventListener("click", () => {
    const files = getScopedFiles();
    const cur = readJson(LS.reviewState, {});
    cur.stagedFiles = files.map((f) => f.path);
    writeJson(LS.reviewState, cur);
    renderAllDiffs();
    toast(`Staged ${files.length} file${files.length === 1 ? "" : "s"} (local review)`);
  });
  document.getElementById("unstage-all-btn")?.addEventListener("click", () => {
    const cur = readJson(LS.reviewState, {});
    cur.stagedFiles = [];
    cur.stagedHunks = [];
    writeJson(LS.reviewState, cur);
    renderAllDiffs();
    toast("Unstaged all (local review)");
  });
  document.getElementById("revert-all-btn")?.addEventListener("click", async () => {
    const cur = readJson(LS.reviewState, {});
    cur.reverted = [];
    writeJson(LS.reviewState, cur);
    await undoLatestCheckpoint();
  });

  function submitReviewAction(verdict) {
    const commentEl = document.getElementById("review-comment");
    const msg = (commentEl?.value || "").trim();
    logLocalActivity({
      group: verdict === "changes" ? "priority" : "today",
      status: verdict === "changes" ? "err" : "ok",
      title: `Review: ${verdict === "approve" ? "Approved" : verdict === "changes" ? "Requested changes" : "Commented"}`,
      project: window.__pandoraLastState?.workspace_root || "Local workspace",
      detail: msg || verdict,
    });
    if (verdict === "approve") {
      const commitInp = document.getElementById("commit-msg-input");
      if (commitInp && !commitInp.value.trim() && msg) commitInp.value = msg;
      if (commitInp && commitInp.value.trim().length >= 3 && window.__TAURI__?.core?.invoke) {
        document.getElementById("approve-commit-btn")?.click();
      } else {
        toast("Review approved locally");
      }
    } else if (verdict === "changes") {
      toast("Requested changes saved locally");
    } else {
      toast("Review comment saved locally");
    }
    if (commentEl) commentEl.value = "";
  }
  document.getElementById("review-submit-comment")?.addEventListener("click", () => submitReviewAction("comment"));
  document.getElementById("review-submit-request")?.addEventListener("click", () => submitReviewAction("changes"));
  document.getElementById("review-submit-approve")?.addEventListener("click", () => submitReviewAction("approve"));

  /* =========================================================
     4. TASKS FILTER, STATUS DOTS & TASK-TO-THREAD+REVIEW FLOW (Issue 1)
     ========================================================= */
  let taskFilter = "all";
  function renderTaskCards() {
    const q = (document.getElementById("task-search")?.value || "").trim().toLowerCase();
    const meta = window.__pandoraTaskMeta || {};
    const runs = window.__pandoraLastState?.factory_runs || [];
    document.querySelectorAll("[data-task-card]").forEach((card) => {
      const kind = card.dataset.taskCard;
      const latestRun = runs.slice().reverse().find((r) => r.task_kind === kind);
      const status = meta[kind]?.status || (latestRun ? String(latestRun.status || "done").toLowerCase() : "idle");
      const dot = card.querySelector(".status-dot");
      if (dot) dot.className = `status-dot ${status === "running" ? "running" : status === "failed" ? "failed" : status === "passed" || status === "done" ? "passed" : "idle"}`;
      const lastEl = card.querySelector(`[data-task-last="${kind}"]`);
      if (lastEl) {
        if (meta[kind]?.ts) lastEl.textContent = `${status} · ${formatRelTime(meta[kind].ts)}`;
        else if (latestRun) lastEl.textContent = `Last: ${status} (#${latestRun.run_id})`;
        else lastEl.textContent = "Never run";
      }
      const text = card.textContent.toLowerCase();
      const matchQ = !q || text.includes(q);
      const matchF = taskFilter === "all"
        || (taskFilter === "running" && status === "running")
        || (taskFilter === "failed" && status === "failed")
        || (taskFilter === "done" && (status === "passed" || status === "done"));
      card.hidden = !(matchQ && matchF);
    });
  }

  // Clicking a task opens Thread in center + Review pane on right (not inside Tasks list!)
  document.querySelectorAll("[data-task-card]").forEach((card) => {
    const openTaskWorkspace = () => {
      const title = card.querySelector("strong")?.textContent || card.dataset.taskCard || "Task";
      gotoTab("chat");
      const titleEl = document.getElementById("page-title");
      if (titleEl) titleEl.textContent = title;
      setSidePanelOpen(true, "diff");
    };
    card.addEventListener("click", (e) => {
      if (e.target.closest?.(".factory-run-btn")) return;
      openTaskWorkspace();
    });
    card.addEventListener("keydown", (e) => {
      if (e.key === "Enter" || e.key === " ") {
        if (e.target.closest?.(".factory-run-btn")) return;
        e.preventDefault();
        openTaskWorkspace();
      }
    });
  });

  document.getElementById("task-search")?.addEventListener("input", renderTaskCards);
  document.querySelectorAll("[data-task-filter]").forEach((btn) => {
    btn.addEventListener("click", () => {
      taskFilter = btn.dataset.taskFilter || "all";
      document.querySelectorAll("[data-task-filter]").forEach((b) => b.classList.toggle("active", b === btn));
      renderTaskCards();
    });
  });
  document.getElementById("tasks-create-btn")?.addEventListener("click", () => {
    gotoTab("scheduled");
    document.getElementById("sched-create-btn")?.click();
  });

  /* =========================================================
     5. SCHEDULED (localStorage-backed)
     ========================================================= */
  let schedFilter = "all";
  let editingSchedId = null;

  function renderScheduled() {
    const listEl = document.getElementById("sched-list");
    if (!listEl) return;
    const q = (document.getElementById("sched-search")?.value || "").trim().toLowerCase();
    const items = readJson(LS.scheduled, []);
    const filtered = items.filter((it) => {
      if (schedFilter === "active" && it.paused) return false;
      if (schedFilter === "paused" && !it.paused) return false;
      if (!q) return true;
      return `${it.name} ${it.project} ${it.prompt} ${it.skills}`.toLowerCase().includes(q);
    });
    listEl.innerHTML = "";
    if (!filtered.length) {
      const emp = el("div", "empty-state");
      emp.appendChild(el("strong", "", "No scheduled tasks"));
      emp.appendChild(el("span", "", "Create a schedule to save recurring prompts on this device."));
      listEl.appendChild(emp);
      return;
    }
    filtered.forEach((it) => {
      const row = el("div", "sched-row-item");
      const main = el("div", "row-main");
      main.appendChild(el("span", "row-title", it.name));
      main.appendChild(el("span", "row-meta", `${formatNextRun(it)}${it.project ? ` · ${it.project}` : ""}`));
      row.appendChild(main);

      const act = el("div", "row-actions");
      const runBtn = el("button", "m3-btn m3-btn-outlined m3-btn-xs", "Run now");
      runBtn.type = "button";
      runBtn.addEventListener("click", () => {
        logLocalActivity({ group: "today", status: "ok", title: `Ran scheduled: ${it.name}`, project: it.project || "Local", detail: it.prompt });
        gotoTab("chat");
        const inp = document.getElementById("chat-input");
        if (inp) {
          inp.value = it.prompt;
          inp.dispatchEvent(new Event("input"));
          if (window.__TAURI__?.core?.invoke) document.getElementById("send-chat-btn")?.click();
          else toast(`Queued "${it.name}" in chat`);
        }
      });

      const editBtn = el("button", "m3-btn m3-btn-ghost m3-btn-xs", "Edit");
      editBtn.type = "button";
      editBtn.addEventListener("click", () => {
        editingSchedId = it.id;
        const form = document.getElementById("sched-form");
        if (form) form.hidden = false;
        document.getElementById("sched-name").value = it.name || "";
        document.getElementById("sched-project").value = it.project || "";
        document.getElementById("sched-prompt").value = it.prompt || "";
        document.getElementById("sched-skills").value = it.skills || "";
        document.getElementById("sched-freq").value = it.freq || "daily";
        document.getElementById("sched-time").value = it.time || "08:00";
        document.getElementById("sched-custom").value = it.customMinutes || 60;
        document.getElementById("sched-where").value = it.where || "project";
        document.getElementById("sched-custom-wrap").hidden = it.freq !== "custom";
        document.getElementById("sched-name")?.focus();
      });

      const pauseBtn = el("button", "m3-btn m3-btn-ghost m3-btn-xs", it.paused ? "Resume" : "Pause");
      pauseBtn.type = "button";
      pauseBtn.addEventListener("click", () => {
        const all = readJson(LS.scheduled, []);
        const target = all.find((x) => x.id === it.id);
        if (target) target.paused = !target.paused;
        writeJson(LS.scheduled, all);
        renderScheduled();
        toast(`${target?.paused ? "Paused" : "Resumed"} "${it.name}"`);
      });

      const delBtn = el("button", "m3-btn m3-btn-ghost m3-btn-xs", "Delete");
      delBtn.type = "button";
      delBtn.addEventListener("click", () => {
        const prev = readJson(LS.scheduled, []);
        writeJson(LS.scheduled, prev.filter((x) => x.id !== it.id));
        renderScheduled();
        toast(`Deleted "${it.name}"`, {
          actionLabel: "Undo",
          onAction: () => {
            writeJson(LS.scheduled, prev);
            renderScheduled();
          },
        });
      });

      act.appendChild(runBtn);
      act.appendChild(editBtn);
      act.appendChild(pauseBtn);
      act.appendChild(delBtn);
      row.appendChild(act);
      listEl.appendChild(row);
    });
  }

  document.getElementById("sched-create-btn")?.addEventListener("click", () => {
    editingSchedId = null;
    const form = document.getElementById("sched-form");
    if (!form) return;
    form.reset();
    document.getElementById("sched-error").textContent = "";
    document.getElementById("sched-custom-wrap").hidden = true;
    form.hidden = false;
    document.getElementById("sched-name")?.focus();
  });
  document.getElementById("sched-cancel-btn")?.addEventListener("click", () => {
    const form = document.getElementById("sched-form");
    if (form) form.hidden = true;
    editingSchedId = null;
  });
  document.getElementById("sched-freq")?.addEventListener("change", (e) => {
    const wrap = document.getElementById("sched-custom-wrap");
    if (wrap) wrap.hidden = e.target.value !== "custom";
  });
  document.getElementById("sched-form")?.addEventListener("submit", (e) => {
    e.preventDefault();
    const name = document.getElementById("sched-name").value.trim();
    const prompt = document.getElementById("sched-prompt").value.trim();
    const err = document.getElementById("sched-error");
    if (name.length < 2) { err.textContent = "Name must be at least 2 characters."; return; }
    if (prompt.length < 3) { err.textContent = "Prompt must be at least 3 characters."; return; }
    err.textContent = "";
    const entry = {
      id: editingSchedId || `sch-${Date.now()}`,
      name,
      project: document.getElementById("sched-project").value.trim(),
      prompt,
      skills: document.getElementById("sched-skills").value.trim(),
      freq: document.getElementById("sched-freq").value,
      time: document.getElementById("sched-time").value || "08:00",
      customMinutes: parseInt(document.getElementById("sched-custom").value, 10) || 60,
      where: document.getElementById("sched-where").value,
      paused: false,
    };
    const all = readJson(LS.scheduled, []);
    const idx = all.findIndex((x) => x.id === entry.id);
    if (idx >= 0) {
      entry.paused = all[idx].paused;
      all[idx] = entry;
    } else {
      all.unshift(entry);
    }
    writeJson(LS.scheduled, all);
    document.getElementById("sched-form").hidden = true;
    editingSchedId = null;
    logLocalActivity({ group: "today", status: "ok", title: `Scheduled: ${entry.name}`, project: entry.project || "Local", detail: formatNextRun(entry) });
    renderScheduled();
    toast(`Saved "${entry.name}"`);
  });
  document.getElementById("sched-search")?.addEventListener("input", renderScheduled);
  document.querySelectorAll("[data-sched-filter]").forEach((btn) => {
    btn.addEventListener("click", () => {
      schedFilter = btn.dataset.schedFilter || "all";
      document.querySelectorAll("[data-sched-filter]").forEach((b) => b.classList.toggle("active", b === btn));
      renderScheduled();
    });
  });

  /* =========================================================
     6. ACTIVITY FEED (Priority / Today / Yesterday)
     ========================================================= */
  let activityFilter = "all";
  function renderActivityFeed() {
    const feed = document.getElementById("activity-feed");
    if (!feed) return;
    const q = (document.getElementById("activity-search")?.value || "").trim().toLowerCase();
    const items = [];

    // Pending takeover dots & failed tasks -> Priority
    (window.__pandoraLastDots || []).forEach((d) => {
      const hasTakeover = Boolean(d.pending_takeover);
      items.push({
        group: hasTakeover ? "priority" : "today",
        status: hasTakeover ? "err" : (d.state === "running" ? "running" : "ok"),
        title: `${d.name || d.dot_id}${hasTakeover ? " — needs approval" : ""}`,
        project: d.goal || "Always-On Dot",
        meta: String(d.state || "active"),
      });
    });

    (window.__pandoraLastState?.factory_runs || []).slice().reverse().slice(0, 10).forEach((r, idx) => {
      const st = String(r.status || "done").toLowerCase();
      items.push({
        group: st === "failed" ? "priority" : (idx < 6 ? "today" : "yesterday"),
        status: st === "failed" ? "failed" : "passed",
        title: `Task: ${r.task_kind}`,
        project: r.summary || "Workspace task",
        meta: st,
      });
    });

    readJson(LS.activity, []).forEach((a) => {
      const ageHr = (Date.now() - (a.ts || Date.now())) / 3600000;
      const g = a.group === "priority" ? "priority" : (ageHr >= 24 ? "yesterday" : "today");
      items.push({
        group: g,
        status: a.status || "ok",
        title: a.title,
        project: a.project || "Local workspace",
        meta: formatRelTime(a.ts),
      });
    });

    const filtered = items.filter((it) => {
      if (activityFilter !== "all" && it.group !== activityFilter) return false;
      if (!q) return true;
      return `${it.title} ${it.project} ${it.meta}`.toLowerCase().includes(q);
    });

    feed.innerHTML = "";
    const groups = [
      ["priority", "Priority"],
      ["today", "Today"],
      ["yesterday", "Yesterday"],
    ];
    let totalShown = 0;
    groups.forEach(([key, label]) => {
      const subset = filtered.filter((x) => x.group === key);
      if (!subset.length) return;
      totalShown += subset.length;
      const sec = el("div", "");
      sec.appendChild(el("div", "activity-group-title", label));
      const wrap = el("div", "row-list");
      subset.forEach((it) => {
        const row = el("div", "activity-row");
        row.appendChild(el("span", `status-dot ${it.status}`));
        const main = el("div", "row-main");
        main.appendChild(el("span", "row-title", it.title));
        main.appendChild(el("span", "row-meta", it.project));
        row.appendChild(main);
        row.appendChild(el("span", "row-meta", it.meta));
        wrap.appendChild(row);
      });
      sec.appendChild(wrap);
      feed.appendChild(sec);
    });

    if (!totalShown) {
      const emp = el("div", "empty-state");
      emp.appendChild(el("strong", "", "All quiet"));
      emp.appendChild(el("span", "", "Runs, reviews, and scheduled prompts appear here."));
      feed.appendChild(emp);
    }
  }
  document.getElementById("activity-search")?.addEventListener("input", renderActivityFeed);
  document.querySelectorAll("[data-activity-filter]").forEach((btn) => {
    btn.addEventListener("click", () => {
      activityFilter = btn.dataset.activityFilter || "all";
      document.querySelectorAll("[data-activity-filter]").forEach((b) => b.classList.toggle("active", b === btn));
      renderActivityFeed();
    });
  });

  /* =========================================================
     7. PULL REQUESTS (localStorage-backed + shared diff reviewer)
     ========================================================= */
  let prFilter = "all";
  let openPrId = null;

  function renderPullRequests() {
    const listEl = document.getElementById("pr-list");
    const detailEl = document.getElementById("pr-detail");
    if (!listEl || !detailEl) return;
    const all = readJson(LS.prs, []);
    const q = (document.getElementById("pr-search")?.value || "").trim().toLowerCase();

    if (openPrId) {
      const pr = all.find((x) => x.id === openPrId);
      if (pr) {
        listEl.hidden = true;
        detailEl.hidden = false;
        document.getElementById("pr-detail-title").textContent = pr.title;
        document.getElementById("pr-detail-meta").textContent = `${pr.source} → ${pr.target} · local draft`;
        document.getElementById("pr-detail-status").textContent = pr.status;
        const files = parseUnifiedDiff(pr.status_lines || [], pr.diff_text || "");
        const host = document.getElementById("pr-detail-files");
        if (files.length) renderReviewInspector(host, files, `pr-${pr.id}`);
        else {
          host.innerHTML = "";
          host.appendChild(el("div", "hint", "No diff snapshot attached to this draft PR."));
        }
        return;
      }
      openPrId = null;
    }

    listEl.hidden = false;
    detailEl.hidden = true;
    const filtered = all.filter((p) => {
      if (prFilter !== "all" && p.status !== prFilter) return false;
      if (!q) return true;
      return `${p.title} ${p.source} ${p.target}`.toLowerCase().includes(q);
    });
    listEl.innerHTML = "";
    if (!filtered.length) {
      const emp = el("div", "empty-state");
      emp.appendChild(el("strong", "", "No pull requests yet"));
      emp.appendChild(el("span", "", "Create a local review request from your current workspace diff."));
      listEl.appendChild(emp);
      return;
    }
    filtered.forEach((p) => {
      const row = el("div", "pr-row");
      const main = el("div", "row-main");
      main.appendChild(el("span", "row-title", p.title));
      main.appendChild(el("span", "row-meta", `${p.source} → ${p.target} · ${formatRelTime(p.ts)}`));
      row.appendChild(main);
      const act = el("div", "row-actions");
      act.appendChild(el("span", `status-pill ${p.status === "approved" ? "passed" : p.status === "changes" ? "failed" : ""}`, p.status));
      const openBtn = el("button", "m3-btn m3-btn-outlined m3-btn-xs", "Open");
      openBtn.type = "button";
      openBtn.addEventListener("click", () => { openPrId = p.id; renderPullRequests(); });
      act.appendChild(openBtn);
      row.appendChild(act);
      listEl.appendChild(row);
    });
  }

  document.getElementById("pr-create-btn")?.addEventListener("click", () => {
    const f = document.getElementById("pr-form");
    if (f) {
      f.hidden = false;
      document.getElementById("pr-title-input")?.focus();
    }
  });
  document.getElementById("pr-cancel-btn")?.addEventListener("click", () => {
    const f = document.getElementById("pr-form");
    if (f) f.hidden = true;
  });
  document.getElementById("pr-form")?.addEventListener("submit", (e) => {
    e.preventDefault();
    const title = document.getElementById("pr-title-input").value.trim();
    const err = document.getElementById("pr-form-error");
    if (title.length < 3) { err.textContent = "Title must be at least 3 characters."; return; }
    err.textContent = "";
    const attach = document.getElementById("pr-attach-diff").checked;
    const snap = attach ? (window.__pandoraLastDiff || {}) : {};
    const pr = {
      id: `pr-${Date.now()}`,
      title,
      source: document.getElementById("pr-source-input").value.trim() || "studio-rebuild-v1",
      target: document.getElementById("pr-target-input").value.trim() || "main",
      status: "open",
      status_lines: snap.status_lines || [],
      diff_text: snap.diff_text || "",
      ts: Date.now(),
    };
    const all = readJson(LS.prs, []);
    all.unshift(pr);
    writeJson(LS.prs, all);
    document.getElementById("pr-form").hidden = true;
    document.getElementById("pr-title-input").value = "";
    logLocalActivity({ group: "today", status: "ok", title: `Created PR: ${pr.title}`, project: `${pr.source} → ${pr.target}` });
    renderPullRequests();
    toast("Created local pull request");
  });
  document.getElementById("pr-back-btn")?.addEventListener("click", () => { openPrId = null; renderPullRequests(); });
  document.getElementById("pr-search")?.addEventListener("input", renderPullRequests);
  document.querySelectorAll("[data-pr-filter]").forEach((btn) => {
    btn.addEventListener("click", () => {
      prFilter = btn.dataset.prFilter || "all";
      document.querySelectorAll("[data-pr-filter]").forEach((b) => b.classList.toggle("active", b === btn));
      renderPullRequests();
    });
  });

  function submitPrVerdict(status) {
    if (!openPrId) return;
    const all = readJson(LS.prs, []);
    const pr = all.find((x) => x.id === openPrId);
    if (!pr) return;
    if (status === "approved" || status === "changes") pr.status = status;
    writeJson(LS.prs, all);
    const note = (document.getElementById("pr-review-comment")?.value || "").trim();
    logLocalActivity({
      group: status === "changes" ? "priority" : "today",
      status: status === "changes" ? "failed" : "passed",
      title: `PR ${status}: ${pr.title}`,
      project: note || `${pr.source} → ${pr.target}`,
    });
    if (document.getElementById("pr-review-comment")) document.getElementById("pr-review-comment").value = "";
    toast(`PR review saved: ${status}`);
    renderPullRequests();
  }
  document.getElementById("pr-submit-comment")?.addEventListener("click", () => submitPrVerdict("commented"));
  document.getElementById("pr-submit-request")?.addEventListener("click", () => submitPrVerdict("changes"));
  document.getElementById("pr-submit-approve")?.addEventListener("click", () => submitPrVerdict("approved"));

  /* =========================================================
     8. PLUGINS 2-COLUMN GRID
     ========================================================= */
  let pluginFilter = "all";
  function renderPluginsGrid() {
    const grid = document.getElementById("desktop-plugins-list");
    if (!grid) return;
    const q = (document.getElementById("plugin-search")?.value || "").trim().toLowerCase();
    const packs = window.__pandoraLastPacks || [];
    const filtered = packs.filter((p) => {
      const on = Boolean(p.enabled);
      if (pluginFilter === "on" && !on) return false;
      if (pluginFilter === "off" && on) return false;
      if (!q) return true;
      return `${p.display_name || ""} ${p.pack_id || ""} ${p.description || ""}`.toLowerCase().includes(q);
    });
    grid.innerHTML = "";
    if (!filtered.length) {
      const emp = el("div", "empty-state");
      emp.appendChild(el("strong", "", "No plugins found"));
      emp.appendChild(el("span", "", "Connect to the local runtime to list signed capability packs."));
      grid.appendChild(emp);
      return;
    }
    filtered.forEach((p) => {
      const on = Boolean(p.enabled);
      const row = el("div", "plugin-row");
      const name = p.display_name || p.pack_id || "Plugin";
      row.appendChild(el("div", "plugin-logo", name.slice(0, 2).toUpperCase()));
      const info = el("div", "plugin-info");
      info.appendChild(el("span", "plugin-title", name));
      info.appendChild(el("span", "plugin-desc", p.description || (on ? "Enabled on this device" : "Available to enable")));
      row.appendChild(info);

      const btn = el("button", "sb-icon-btn", on ? "•••" : "+");
      btn.type = "button";
      btn.title = on ? "Disable plugin" : "Enable plugin";
      btn.setAttribute("aria-label", `${on ? "Disable" : "Enable"} ${name}`);
      btn.addEventListener("click", async () => {
        if (typeof window.__pandoraTogglePlugin === "function") {
          try {
            await window.__pandoraTogglePlugin(p.pack_id, !on);
            toast(`${name} ${!on ? "enabled" : "disabled"}`);
          } catch (err) {
            toast(`Toggle failed: ${err}`, true);
          }
        } else {
          toast(`${name} toggled (preview)`);
        }
      });
      row.appendChild(btn);
      grid.appendChild(row);
    });
  }
  document.getElementById("plugin-search")?.addEventListener("input", renderPluginsGrid);
  document.querySelectorAll("[data-plugin-filter]").forEach((btn) => {
    btn.addEventListener("click", () => {
      pluginFilter = btn.dataset.pluginFilter || "all";
      document.querySelectorAll("[data-plugin-filter]").forEach((b) => b.classList.toggle("active", b === btn));
      renderPluginsGrid();
    });
  });
  document.getElementById("plugin-add-btn")?.addEventListener("click", () => {
    toast("Add custom plugins via the Pandora CLI");
  });

  /* =========================================================
     9. SETTINGS (SECTIONS, PROFILE, APPEARANCE)
     ========================================================= */
  function openSettingsSection(section) {
    document.querySelectorAll(".settings-link").forEach((l) => {
      l.classList.toggle("active", l.dataset.section === section);
    });
    document.querySelectorAll(".settings-panel").forEach((p) => {
      p.hidden = p.dataset.panel !== section;
    });
    if (section === "controls") {
      loadPanoptikonControls();
      loadPanoptikonLedger();
      loadPanoptikonPins();
      loadPanoptikonIgnore();
    }
  }
  document.querySelectorAll(".settings-link").forEach((btn) => {
    btn.addEventListener("click", () => openSettingsSection(btn.dataset.section));
  });

  let panoptikonPolicyCache = [];
  function renderPanoptikonPolicyList() {
    const listEl = document.getElementById("panoptikon-modules-list");
    if (!listEl) return;
    const q = (document.getElementById("panoptikon-module-filter")?.value || "").trim().toLowerCase();
    const filtered = panoptikonPolicyCache.filter((m) =>
      !q ||
      String(m.name || "").toLowerCase().includes(q) ||
      String(m.layer || "").toLowerCase().includes(q) ||
      String(m.summary || "").toLowerCase().includes(q)
    );
    listEl.innerHTML = "";
    if (!filtered.length) {
      const empty = document.createElement("div");
      empty.className = "panoptikon-empty";
      empty.textContent = panoptikonPolicyCache.length ? "No matching checks." : "No workspace check policy loaded.";
      listEl.appendChild(empty);
      return;
    }
    filtered.forEach((m) => {
      const row = document.createElement("label");
      row.className = "panoptikon-mod-row";
      const meta = document.createElement("div");
      meta.className = "panoptikon-mod-meta";
      const title = document.createElement("div");
      title.className = "panoptikon-mod-name";
      title.textContent = `${String(m.number).padStart(2, "0")}. ${m.name}`;
      if (m.locked) {
        const badge = document.createElement("span");
        badge.className = "panoptikon-lock-badge";
        badge.textContent = "Locked";
        title.appendChild(badge);
      }
      const desc = document.createElement("div");
      desc.className = "panoptikon-mod-desc";
      desc.textContent = `${m.layer} — ${m.summary}`;
      meta.appendChild(title);
      meta.appendChild(desc);

      const sw = document.createElement("span");
      sw.className = "toggle-switch";
      const inp = document.createElement("input");
      inp.type = "checkbox";
      inp.checked = Boolean(m.enabled);
      inp.disabled = Boolean(m.locked);
      inp.addEventListener("change", () => togglePanoptikonModule(m.id, inp.checked, inp));
      const track = document.createElement("span");
      track.className = "toggle-track";
      const thumb = document.createElement("span");
      thumb.className = "toggle-thumb";
      track.appendChild(thumb);
      sw.appendChild(inp);
      sw.appendChild(track);

      row.appendChild(meta);
      row.appendChild(sw);
      listEl.appendChild(row);
    });
  }

  const PANOPTIKON_BRIDGE_BASE =
    window.__PANDORA_BRIDGE_URL__ ||
    (window.location?.origin?.startsWith("http")
      ? window.location.origin
      : "http://127.0.0.1:47120");
  async function callPanoptikonApi(tauriCmd, tauriArgs, httpPath, httpOpts = {}) {
    const inv = window.__TAURI__?.core?.invoke;
    if (inv) {
      return await inv(tauriCmd, tauriArgs);
    }
    const headers = { "Content-Type": "application/json", ...(httpOpts.headers || {}) };
    const token = window.__pandoraBridgeToken || window.__PANDORA_BRIDGE_TOKEN__;
    if (token) headers.Authorization = `Bearer ${token}`;
    const res = await fetch(`${PANOPTIKON_BRIDGE_BASE}${httpPath}`, {
      ...httpOpts,
      headers,
    });
    const data = await res.json().catch(() => ({}));
    if (!res.ok) throw new Error(data.error || `HTTP ${res.status}`);
    return data;
  }

  async function loadPanoptikonControls() {
    const listEl = document.getElementById("panoptikon-modules-list");
    try {
      const res = await callPanoptikonApi("get_panoptikon_policy", {}, "/api/panoptikon/policy");
      panoptikonPolicyCache = Array.isArray(res?.modules) ? res.modules : [];
      renderPanoptikonPolicyList();
    } catch (err) {
      if (listEl) {
        listEl.innerHTML = "";
        const msg = document.createElement("div");
        msg.className = "panoptikon-empty";
        msg.textContent = window.__TAURI__?.core?.invoke
          ? `Failed to load workspace check policy: ${err?.message || err || "error"}`
          : "Workspace check controls unavailable (local runtime offline).";
        listEl.appendChild(msg);
      }
    }
  }

  async function togglePanoptikonModule(moduleId, enabled, checkboxEl) {
    try {
      const res = await callPanoptikonApi(
        "set_panoptikon_policy",
        { module: moduleId, enabled },
        "/api/panoptikon/policy",
        { method: "POST", body: JSON.stringify({ module: moduleId, enabled }) }
      );
      panoptikonPolicyCache = Array.isArray(res?.modules) ? res.modules : panoptikonPolicyCache;
      renderPanoptikonPolicyList();
      refreshReviewIntegrityStrip(true);
    } catch (err) {
      if (checkboxEl) checkboxEl.checked = !enabled;
      toast(String(err || "Could not update check policy"), true);
    }
  }

  async function loadPanoptikonLedger() {
    const statusEl = document.getElementById("panoptikon-ledger-status");
    const listEl = document.getElementById("panoptikon-ledger-list");
    if (!listEl) return;
    try {
      const res = await callPanoptikonApi("get_panoptikon_ledger", {}, "/api/panoptikon/ledger");
      const lessons = Array.isArray(res?.lessons) ? res.lessons : [];
      if (statusEl) {
        const verified = res?.chain_intact ? "Verified" : "Integrity alert";
        statusEl.textContent = `${verified} · ${res?.checked || 0} receipt(s) checked · ${lessons.length} distilled lesson(s)`;
      }
      const entries = Array.isArray(res?.entries) ? res.entries : [];
      const metrics = Array.isArray(res?.metrics) ? res.metrics : [];
      listEl.innerHTML = "";
      if (!entries.length && !lessons.length && !metrics.length) {
        const empty = document.createElement("div");
        empty.className = "panoptikon-empty";
        empty.textContent = "No recorded audit receipts yet. Run a workspace scan to append one.";
        listEl.appendChild(empty);
        return;
      }
      if (metrics.length >= 2) {
        const ordered = [...metrics].reverse();
        const w = 160;
        const h = 24;
        const pts = ordered
          .map((m, idx) => {
            const x = (idx / Math.max(1, ordered.length - 1)) * w;
            const score = Math.max(0, Math.min(1000, Number(m.panoptes_score ?? 1000)));
            const y = h - 2 - (score / 1000) * (h - 4);
            return `${x.toFixed(1)},${y.toFixed(1)}`;
          })
          .join(" ");
        const sparkWrap = document.createElement("div");
        sparkWrap.className = "panoptikon-ledger-row";
        const svgNs = "http://www.w3.org/2000/svg";
        const svg = document.createElementNS(svgNs, "svg");
        svg.setAttribute("width", String(w));
        svg.setAttribute("height", String(h));
        svg.setAttribute("viewBox", `0 0 ${w} ${h}`);
        svg.setAttribute("aria-label", "PANOPTES score trend");
        const poly = document.createElementNS(svgNs, "polyline");
        poly.setAttribute("fill", "none");
        poly.setAttribute("stroke", "var(--accent)");
        poly.setAttribute("stroke-width", "1.75");
        poly.setAttribute("points", pts);
        svg.appendChild(poly);
        sparkWrap.appendChild(svg);
        const latest = ordered[ordered.length - 1];
        const lbl = document.createElement("span");
        lbl.textContent = ` Trend (${ordered.length} scans · latest ${latest?.panoptes_score ?? 1000}/1000)`;
        sparkWrap.appendChild(lbl);
        listEl.appendChild(sparkWrap);
      }
      entries.slice(-8).reverse().forEach((entry) => {
        const item = document.createElement("div");
        item.className = "panoptikon-ledger-row";
        const hashShort = String(entry.hash || "").slice(0, 12);
        item.textContent = `[${hashShort}] ${entry.payload || entry.id}`;
        listEl.appendChild(item);
      });
      if (lessons.length) {
        const subHead = document.createElement("div");
        subHead.className = "panoptikon-lessons-head";
        subHead.textContent = "Recurring Lessons";
        listEl.appendChild(subHead);
        lessons.slice(0, 5).forEach((lesson) => {
          const row = document.createElement("div");
          row.className = "panoptikon-lesson-row";
          row.textContent = `[${lesson.count}x] ${lesson.signature} — ${lesson.suggested_rule}`;
          listEl.appendChild(row);
        });
      }
    } catch (err) {
      if (statusEl) {
        statusEl.textContent = window.__TAURI__?.core?.invoke
          ? `Ledger unavailable: ${err?.message || err || "error"}`
          : "Audit ledger unavailable (local runtime offline)";
      }
    }
  }

  document.getElementById("panoptikon-module-filter")?.addEventListener("input", renderPanoptikonPolicyList);
  document.getElementById("btn-refresh-ledger")?.addEventListener("click", loadPanoptikonLedger);

  async function loadPanoptikonPins() {
    const statusEl = document.getElementById("panoptikon-pins-status");
    const listEl = document.getElementById("panoptikon-pins-list");
    if (!listEl) return;
    try {
      const res = await callPanoptikonApi("get_panoptikon_pins", {}, "/api/panoptikon/pins");
      const pins = Array.isArray(res?.pins) ? res.pins : [];
      const drifts = Array.isArray(res?.drifts) ? res.drifts : [];
      const driftSet = new Set(drifts.map((d) => d.rel_path));
      if (statusEl) {
        statusEl.textContent = drifts.length
          ? `${pins.length} pinned · ${drifts.length} drift alert(s)`
          : `${pins.length} pinned · all intact`;
      }
      listEl.innerHTML = "";
      if (!pins.length) {
        listEl.appendChild(el("div", "panoptikon-empty", "No pinned invariant files yet."));
        return;
      }
      pins.forEach((p) => {
        const drifted = driftSet.has(p.rel_path);
        const row = el(
          "div",
          "panoptikon-ledger-row",
          `${drifted ? "[DRIFT]" : "[OK]"} ${p.rel_path} · ${String(p.sha256 || "").slice(0, 12)}`
        );
        listEl.appendChild(row);
      });
    } catch (err) {
      if (window.__TAURI__?.core?.invoke && statusEl) {
        statusEl.textContent = `Pins unavailable: ${err?.message || err || "error"}`;
      }
    }
  }

  async function pinWorkspaceFile() {
    const inp = document.getElementById("panoptikon-pin-input");
    const relPath = (inp?.value || "").trim();
    if (!relPath) {
      toast("Enter a workspace-relative path to pin");
      return;
    }
    try {
      await callPanoptikonApi("pin_panoptikon_file", { relPath }, "/api/panoptikon/pins", {
        method: "POST",
        body: JSON.stringify({ rel_path: relPath }),
      });
      if (inp) inp.value = "";
      toast(`Pinned ${relPath}`);
      loadPanoptikonPins();
    } catch (err) {
      toast(String(err?.message || err || "Failed to pin file"));
    }
  }

  async function loadPanoptikonIgnore() {
    const area = document.getElementById("panoptikon-ignore-text");
    const statusEl = document.getElementById("panoptikon-ignore-status");
    if (!area) return;
    try {
      const res = await callPanoptikonApi("get_panoptikon_ignore", {}, "/api/panoptikon/ignore");
      area.value = res?.content || "";
      if (statusEl) {
        statusEl.textContent = `${res?.rules_count ?? 0} active rule(s) (MOLOCH & Critical remain locked)`;
      }
    } catch (_) {}
  }

  async function savePanoptikonIgnore() {
    const area = document.getElementById("panoptikon-ignore-text");
    const statusEl = document.getElementById("panoptikon-ignore-status");
    if (!area) return;
    try {
      const res = await callPanoptikonApi(
        "save_panoptikon_ignore",
        { content: area.value },
        "/api/panoptikon/ignore",
        { method: "POST", body: JSON.stringify({ content: area.value }) }
      );
      if (statusEl) {
        statusEl.textContent = `${res?.rules_count ?? 0} active rule(s) saved`;
      }
      toast("Saved .panoptikonignore rules");
    } catch (err) {
      toast(String(err?.message || err || "Failed to save .panoptikonignore"));
    }
  }

  document.getElementById("btn-pin-file")?.addEventListener("click", pinWorkspaceFile);
  document.getElementById("btn-save-ignore")?.addEventListener("click", savePanoptikonIgnore);

  async function refreshFactoryPanels() {
    const txList = document.getElementById("factory-tx-list");
    const harnessRow = document.getElementById("factory-harnesses-list");
    const handoffList = document.getElementById("factory-handoffs-list");
    if (!txList && !harnessRow && !handoffList) return;

    if (txList) {
      try {
        const txs = await callPanoptikonApi("list_patch_transactions", {}, "/api/tx");
        txList.innerHTML = "";
        if (!Array.isArray(txs) || !txs.length) {
          txList.appendChild(el("div", "panoptikon-empty", "No patch checkpoints recorded yet."));
        } else {
          txs.slice(0, 8).forEach((tx) => {
            const row = el("div", "factory-tx-row");
            const meta = el("div", "factory-tx-meta");
            meta.appendChild(
              el("div", "factory-tx-id", `${tx.tx_id} [${tx.status}] · ${(tx.files_changed || []).length} file(s)`)
            );
            meta.appendChild(el("div", "factory-tx-desc", tx.description || ""));
            const actions = el("div", "factory-tx-actions");
            const inspectBtn = el("button", "m3-btn m3-btn-outlined m3-btn-xs", "Diff");
            inspectBtn.type = "button";
            inspectBtn.addEventListener("click", () => inspectPatchTx(tx.tx_id));
            actions.appendChild(inspectBtn);
            if (tx.status !== "rolled_back") {
              const rbBtn = el("button", "m3-btn m3-btn-outlined m3-btn-xs", "Rollback");
              rbBtn.type = "button";
              rbBtn.addEventListener("click", () => rollbackPatchTx(tx.tx_id));
              actions.appendChild(rbBtn);
            }
            row.appendChild(meta);
            row.appendChild(actions);
            txList.appendChild(row);
          });
        }
      } catch (_) {}
    }

    if (harnessRow) {
      try {
        const harnesses = await callPanoptikonApi("list_acp_harnesses", {}, "/api/harnesses");
        harnessRow.innerHTML = "";
        (Array.isArray(harnesses) ? harnesses : []).forEach((h) => {
          const pill = el(
            "span",
            `factory-harness-pill${h.installed ? " is-installed" : ""}`,
            `${h.spec?.display_name || h.spec?.id}: ${h.installed ? "ready" : "missing"}`
          );
          harnessRow.appendChild(pill);
        });
      } catch (_) {}
    }

    if (handoffList) {
      try {
        const handoffs = await callPanoptikonApi("list_harness_handoffs", {}, "/api/handoffs");
        handoffList.innerHTML = "";
        if (!Array.isArray(handoffs) || !handoffs.length) {
          handoffList.appendChild(el("div", "panoptikon-empty", "No handoff packets recorded yet."));
        } else {
          handoffs.slice(0, 6).forEach((pkt) => {
            const row = el("div", "factory-handoff-row");
            const meta = el("div", "factory-handoff-meta");
            meta.appendChild(
              el(
                "div",
                "factory-tx-id",
                `${pkt.handoff_id}: ${pkt.from_harness} -> ${pkt.to_harness} · ${String(pkt.integrity_sha256 || "").slice(0, 10)}`
              )
            );
            meta.appendChild(el("div", "factory-tx-desc", pkt.goal || ""));
            row.appendChild(meta);
            handoffList.appendChild(row);
          });
        }
      } catch (_) {}
    }
  }

  async function inspectPatchTx(txId) {
    const diffEl = document.getElementById("factory-tx-diff-view");
    if (!diffEl) return;
    try {
      const receipt = await callPanoptikonApi(
        "inspect_patch_transaction",
        { txId },
        "/api/tx/inspect",
        { method: "POST", body: JSON.stringify({ tx_id: txId }) }
      );
      diffEl.hidden = false;
      diffEl.textContent = receipt?.unified_diff || `No unified diff for ${txId}`;
    } catch (err) {
      toast(String(err?.message || err || "Could not inspect patch transaction"));
    }
  }

  async function rollbackPatchTx(txId) {
    try {
      await callPanoptikonApi(
        "rollback_patch_transaction",
        { txId },
        "/api/tx/rollback",
        { method: "POST", body: JSON.stringify({ tx_id: txId }) }
      );
      toast(`Rolled back ${txId}`);
      refreshFactoryPanels();
    } catch (err) {
      toast(String(err?.message || err || "Rollback failed"));
    }
  }

  async function launchHarnessHandoff() {
    const sel = document.getElementById("factory-handoff-harness");
    const goalInp = document.getElementById("factory-handoff-goal");
    const toHarness = sel?.value || "agy";
    const goal = (goalInp?.value || "").trim();
    if (!goal) {
      toast("Enter a handoff goal");
      return;
    }
    try {
      await callPanoptikonApi(
        "create_harness_handoff",
        { toHarness, goal },
        "/api/handoffs",
        { method: "POST", body: JSON.stringify({ to_harness: toHarness, goal }) }
      );
      if (goalInp) goalInp.value = "";
      toast(`Handoff packet created for ${toHarness}`);
      refreshFactoryPanels();
    } catch (err) {
      toast(String(err?.message || err || "Could not create handoff"));
    }
  }

  document.getElementById("btn-refresh-factory")?.addEventListener("click", refreshFactoryPanels);
  document.getElementById("factory-launch-handoff")?.addEventListener("click", launchHarnessHandoff);
  document.getElementById("nav-factory")?.addEventListener("click", refreshFactoryPanels);
  document.getElementById("nav-review")?.addEventListener("click", () => refreshReviewIntegrityStrip(false));
  document.getElementById("refresh-git-btn")?.addEventListener("click", () => refreshReviewIntegrityStrip(true));

  // Profile name sync
  const profileInp = document.getElementById("profile-name");
  function syncProfileName(name) {
    const clean = (name || "Local user").trim() || "Local user";
    const u = document.getElementById("sb-username");
    const av = document.getElementById("sb-avatar");
    if (u) u.textContent = clean;
    if (av) av.textContent = clean.slice(0, 1).toUpperCase();
  }
  const savedProfile = localStorage.getItem(LS.profile) || "Local user";
  if (profileInp) {
    profileInp.value = savedProfile;
    profileInp.addEventListener("input", () => {
      localStorage.setItem(LS.profile, profileInp.value);
      syncProfileName(profileInp.value);
    });
  }
  syncProfileName(savedProfile);

  // Appearance live CSS vars
  function applyAppearance(prefs) {
    const r = document.documentElement.style;
    if (prefs.accent) { r.setProperty("--c-link", prefs.accent); r.setProperty("--c-focus", prefs.accent); r.setProperty("--c-toggle-on", prefs.accent); }
    else { r.removeProperty("--c-link"); r.removeProperty("--c-focus"); r.removeProperty("--c-toggle-on"); }
    if (prefs.bg) { r.setProperty("--canvas", prefs.bg); r.setProperty("--bg", prefs.bg); }
    else { r.removeProperty("--canvas"); r.removeProperty("--bg"); }
    if (prefs.fg) { r.setProperty("--fg", prefs.fg); r.setProperty("--text", prefs.fg); }
    else { r.removeProperty("--fg"); r.removeProperty("--text"); }
    if (prefs.uiFont) r.setProperty("--font-sans", prefs.uiFont);
    else r.removeProperty("--font-sans");
    if (prefs.codeFont) r.setProperty("--font-mono", prefs.codeFont);
    else r.removeProperty("--font-mono");
  }
  const savedApp = readJson(LS.appearance, {});
  applyAppearance(savedApp);
  const aAcc = document.getElementById("appearance-accent");
  const aBg = document.getElementById("appearance-bg");
  const aFg = document.getElementById("appearance-fg");
  const aUi = document.getElementById("appearance-ui-font");
  const aCode = document.getElementById("appearance-code-font");
  if (aAcc && savedApp.accent) aAcc.value = savedApp.accent;
  if (aBg && savedApp.bg) aBg.value = savedApp.bg;
  if (aFg && savedApp.fg) aFg.value = savedApp.fg;
  if (aUi && savedApp.uiFont) aUi.value = savedApp.uiFont;
  if (aCode && savedApp.codeFont) aCode.value = savedApp.codeFont;
  function updateAppearance() {
    const prefs = {
      accent: aAcc?.value || "",
      bg: aBg?.value || "",
      fg: aFg?.value || "",
      uiFont: aUi?.value || "",
      codeFont: aCode?.value || "",
    };
    writeJson(LS.appearance, prefs);
    applyAppearance(prefs);
  }
  [aAcc, aBg, aFg, aUi, aCode].forEach((n) => n?.addEventListener("input", updateAppearance));
  document.getElementById("appearance-reset")?.addEventListener("click", () => {
    try { localStorage.removeItem(LS.appearance); } catch (_) {}
    applyAppearance({});
    if (aAcc) aAcc.value = "#8B7CF6";
    if (aBg) aBg.value = "#17171A";
    if (aFg) aFg.value = "#E6E6E6";
    if (aUi) aUi.value = "";
    if (aCode) aCode.value = "";
    toast("Appearance reset");
  });

  // Optional cat mascot — lives ONLY inside Settings > Appearance > Pets (hidden by default)
  const PET_KEY = "pandora-studio-show-pet-mascot";
  const petToggleApp = document.getElementById("toggle-pet-mascot");
  const petToggleTab = document.getElementById("toggle-pet-mascot-tab");
  const petPreviewApp = document.getElementById("pet-mascot-preview");
  const petPreviewTab = document.getElementById("pet-mascot-preview-tab");
  function syncPetMascot(show) {
    const on = Boolean(show);
    if (petToggleApp) petToggleApp.checked = on;
    if (petToggleTab) petToggleTab.checked = on;
    if (petPreviewApp) petPreviewApp.hidden = !on;
    if (petPreviewTab) petPreviewTab.hidden = !on;
    try { localStorage.setItem(PET_KEY, on ? "1" : "0"); } catch (_) {}
  }
  syncPetMascot(localStorage.getItem(PET_KEY) === "1");
  petToggleApp?.addEventListener("change", () => syncPetMascot(petToggleApp.checked));
  petToggleTab?.addEventListener("change", () => syncPetMascot(petToggleTab.checked));

  // UI Mode toggle (Spatial 3D reactive vs Neutral Studio flat) + rAF-batched pointer spotlight/tilt
  const UI_MODE_KEY = "pandora-studio-ui-mode";
  const uiModeSelect = document.getElementById("ui-mode-select");
  const uiModeToggleBtn = document.getElementById("toggle-ui-mode-btn");
  const reducedMotionMq = window.matchMedia("(prefers-reduced-motion: reduce)");

  function applyUiMode(mode) {
    const clean = mode === "neutral" ? "neutral" : "spatial";
    document.body.dataset.uiMode = clean;
    if (uiModeSelect) uiModeSelect.value = clean;
    if (uiModeToggleBtn) {
      const isSpatial = clean === "spatial";
      uiModeToggleBtn.setAttribute("aria-pressed", String(isSpatial));
      const lbl = uiModeToggleBtn.querySelector(".tb-lbl");
      if (lbl) lbl.textContent = isSpatial ? "Spatial 3D" : "Neutral";
    }
    try { localStorage.setItem(UI_MODE_KEY, clean); } catch (_) {}
  }

  let savedUiMode = "spatial";
  try {
    const storedMode = localStorage.getItem(UI_MODE_KEY);
    if (storedMode === "neutral" || storedMode === "spatial") savedUiMode = storedMode;
  } catch (_) {}
  applyUiMode(savedUiMode);

  uiModeSelect?.addEventListener("change", () => applyUiMode(uiModeSelect.value));
  uiModeToggleBtn?.addEventListener("click", () => {
    const next = document.body.dataset.uiMode === "spatial" ? "neutral" : "spatial";
    applyUiMode(next);
    toast(next === "spatial" ? "Spatial 3D UI enabled" : "Neutral Studio UI enabled");
  });
  document.addEventListener("keydown", (ev) => {
    if ((ev.ctrlKey || ev.metaKey) && ev.shiftKey && ev.key.toLowerCase() === "u") {
      ev.preventDefault();
      uiModeToggleBtn?.click();
    }
  });

  const mainStage = document.getElementById("main-content");
  if (mainStage) {
    let rafPending = false;
    let lastClientX = 0;
    let lastClientY = 0;
    let activeHoverEl = null;

    const resetTilt = (node) => {
      if (!node) return;
      node.style.removeProperty("--rx");
      node.style.removeProperty("--ry");
      node.style.removeProperty("--tz");
    };

    mainStage.addEventListener("pointermove", (ev) => {
      if (document.body.dataset.uiMode !== "spatial" || reducedMotionMq.matches) return;
      lastClientX = ev.clientX;
      lastClientY = ev.clientY;
      const target = ev.target instanceof Element
        ? ev.target.closest(".prompt-chip.tile, .m3-card, .composer-box, .panoptikon-mod-row")
        : null;
      if (activeHoverEl && activeHoverEl !== target) resetTilt(activeHoverEl);
      activeHoverEl = target;

      if (rafPending) return;
      rafPending = true;
      requestAnimationFrame(() => {
        rafPending = false;
        const stageRect = mainStage.getBoundingClientRect();
        const cardRect = activeHoverEl ? activeHoverEl.getBoundingClientRect() : null;
        mainStage.style.setProperty("--mx", `${lastClientX - stageRect.left}px`);
        mainStage.style.setProperty("--my", `${lastClientY - stageRect.top}px`);

        if (activeHoverEl && cardRect && cardRect.width > 0 && cardRect.height > 0) {
          const x = lastClientX - cardRect.left;
          const y = lastClientY - cardRect.top;
          activeHoverEl.style.setProperty("--x", `${x}px`);
          activeHoverEl.style.setProperty("--y", `${y}px`);
          if (activeHoverEl.classList.contains("prompt-chip")) {
            const nx = (x / cardRect.width - 0.5) * 2;
            const ny = (y / cardRect.height - 0.5) * 2;
            activeHoverEl.style.setProperty("--ry", `${(nx * 5).toFixed(2)}deg`);
            activeHoverEl.style.setProperty("--rx", `${(-ny * 5).toFixed(2)}deg`);
            activeHoverEl.style.setProperty("--tz", "4px");
          }
        }
      });
    }, { passive: true });

    mainStage.addEventListener("pointerleave", () => {
      resetTilt(activeHoverEl);
      activeHoverEl = null;
    });

    reducedMotionMq.addEventListener("change", () => {
      if (reducedMotionMq.matches) {
        resetTilt(activeHoverEl);
        activeHoverEl = null;
      }
    });
  }

  // Real-density topbar context pill + composer runtime meta + project-aware suggestion tile
  function syncTopbarAndComposerMeta(state) {
    const branch = state?.git_branch || "studio-rebuild-v1";
    const model = state?.provider?.model || document.getElementById("model-label")?.textContent?.trim() || "qwen2.5-coder:7b";
    const proto = state?.provider?.protocol || "ollama";
    const rawP95 = document.getElementById("desktop-p95-pill")?.textContent || "";
    const latMatch = rawP95.match(/(\d+(?:\.\d+)?)\s*ms/i);
    const latNum = latMatch ? parseFloat(latMatch[1]) : 14;
    const latency = latNum > 0 ? `${Math.round(latNum)}ms` : "<1ms";
    const mode = localStorage.getItem(LS.mode) === "worktree" ? "Worktree" : "Local";

    const ctxPill = document.getElementById("topbar-context-pill");
    if (ctxPill) ctxPill.textContent = `${branch} • ${model} • ${latency}`;

    const rtLbl = document.getElementById("composer-runtime-label");
    if (rtLbl) rtLbl.textContent = `${proto} • ${model} • ${mode}`;

    const wsRoot = state?.workspace_root || document.getElementById("ws-path-input")?.value || "";
    const projName = wsRoot.split(/[\\/]/).filter(Boolean).pop() || "AGENT-PANDORA";
    const archTile = document.getElementById("tile-arch-title");
    if (archTile) archTile.textContent = `Summarize ${projName} architecture`;
  }

  /* =========================================================
     10. EVENT BRIDGE FROM app.js & INITIAL RENDER
     ========================================================= */
  window.addEventListener("pandora:tabchange", (e) => {
    const name = e.detail?.name || "chat";
    const raw = e.detail?.rawName || name;
    const titleEl = document.getElementById("page-title");
    if (titleEl) titleEl.textContent = PAGE_TITLES[name] || "Pandora";
    setDrawerOpen(false);
    if (name === "chat" && (raw === "new-chat" || !(window.__pandoraLastState?.chat_history || []).length)) {
      window.__pandoraActiveThreadEdited = false;
      setSidePanelOpen(false);
      renderAllDiffs();
    } else if (name === "cockpit") {
      const dot = document.getElementById("activity-unread");
      if (dot) dot.hidden = true;
      renderActivityFeed();
    } else if (name === "factory") {
      renderTaskCards();
    } else if (name === "review") {
      setSidePanelOpen(false);
      renderAllDiffs();
    } else if (name === "pulls") {
      renderPullRequests();
    } else if (name === "scheduled") {
      renderScheduled();
    } else if (name === "plugins") {
      renderPluginsGrid();
    } else if (name === "provider" && window.__pandoraPendingSettingsSection) {
      openSettingsSection(window.__pandoraPendingSettingsSection);
      window.__pandoraPendingSettingsSection = null;
    }
  });

  window.addEventListener("pandora:state", (e) => {
    renderSidebarLists(e.detail);
    syncTopbarAndComposerMeta(e.detail);
    renderTaskCards();
    renderActivityFeed();
    renderAllDiffs();
  });
  window.addEventListener("pandora:diff", renderAllDiffs);
  window.addEventListener("pandora:tx", renderAllDiffs);
  window.addEventListener("pandora:ops", () => {
    renderPluginsGrid();
    renderActivityFeed();
  });
  window.addEventListener("pandora:taskrun", (e) => {
    renderTaskCards();
    if (e.detail?.status && e.detail.status !== "running") {
      logLocalActivity({
        group: e.detail.status === "failed" ? "priority" : "today",
        status: e.detail.status === "failed" ? "failed" : "passed",
        title: `Task ${e.detail.status}: ${e.detail.taskKind}`,
        project: window.__pandoraLastState?.workspace_root || "Local workspace",
      });
    }
  });

  // Initial draw (works even before Tauri responds)
  renderSidebarLists(window.__pandoraLastState || null);
  syncTopbarAndComposerMeta(window.__pandoraLastState || null);
  renderTaskCards();
  renderAllDiffs();
  renderScheduled();
  renderPullRequests();
  renderPluginsGrid();
  renderActivityFeed();
  if (window.__pandoraPendingSettingsSection) {
    openSettingsSection(window.__pandoraPendingSettingsSection);
    window.__pandoraPendingSettingsSection = null;
  }
})();
