#![forbid(unsafe_code)]

pub const DASHBOARD_HTML: &str = r##"<!DOCTYPE html>
<html lang="en">
<head>
    <meta charset="utf-8">
    <meta name="viewport" content="width=device-width, initial-scale=1.0, maximum-scale=1.0, user-scalable=no, viewport-fit=cover">
    <meta name="apple-mobile-web-app-capable" content="yes">
    <meta name="apple-mobile-web-app-status-bar-style" content="black-translucent">
    <meta name="theme-color" content="#0a0d14">
    <link rel="manifest" href="/manifest.webmanifest">
    <title>AGENT-PANDORA Cockpit Web v3.0.10</title>
    <style>
        :root {
            --bg: #0a0d14;
            --surface: #121824ee;
            --border: #1e293b;
            --cyan: #00f0ff;
            --purple: #8b5cf6;
            --emerald: #10b981;
            --amber: #f59e0b;
            --ruby: #ef4444;
            --text: #f8fafc;
            --muted: #94a3b8;
        }
        * { box-sizing: border-box; }
        body {
            margin: 0;
            padding: env(safe-area-inset-top, 12px) 12px env(safe-area-inset-bottom, 80px) 12px;
            background: var(--bg);
            color: var(--text);
            font-family: ui-monospace, "SF Mono", Monaco, "Cascadia Code", "Roboto Mono", Consolas, monospace;
            font-size: 13px;
        }
        header {
            display: flex;
            flex-wrap: wrap;
            justify-content: space-between;
            align-items: center;
            padding: 12px 16px;
            background: var(--surface);
            border: 1px solid var(--cyan);
            border-radius: 8px;
            margin-bottom: 12px;
        }
        .brand {
            font-weight: 700;
            color: var(--cyan);
            letter-spacing: 0.05em;
        }
        .badge {
            display: inline-block;
            padding: 4px 8px;
            border-radius: 4px;
            font-size: 11px;
            font-weight: 700;
            background: rgba(16, 185, 129, 0.15);
            color: var(--emerald);
            border: 1px solid var(--emerald);
        }
        .sparkline-box {
            margin-bottom: 12px;
            padding: 8px 12px;
            background: var(--surface);
            border: 1px solid var(--border);
            border-radius: 8px;
        }
        .sparkline-label {
            font-size: 11px;
            color: var(--muted);
            margin-bottom: 4px;
            display: flex;
            justify-content: space-between;
        }
        canvas#sparkline {
            width: 100%;
            height: 38px;
            display: block;
            border-radius: 4px;
            background: #0d121d;
        }
        .grid-9 {
            display: grid;
            grid-template-columns: repeat(3, 1fr);
            gap: 10px;
        }
        .grid-12 {
            display: grid;
            grid-template-columns: repeat(4, 1fr);
            gap: 10px;
        }
        .panel-card {
            background: var(--surface);
            border: 1px solid var(--border);
            border-radius: 8px;
            padding: 12px;
            transition: border-color 0.2s ease;
        }
        .panel-card:hover { border-color: var(--cyan); }
        .panel-title {
            display: flex;
            justify-content: space-between;
            font-weight: 700;
            color: var(--cyan);
            margin-bottom: 6px;
        }
        .panel-headline { color: var(--text); margin-bottom: 8px; font-size: 12px; }
        .metric-row {
            display: flex;
            justify-content: space-between;
            color: var(--muted);
            font-size: 11px;
            padding: 2px 0;
        }
        .dock {
            position: fixed;
            bottom: 0;
            left: 0;
            right: 0;
            background: var(--surface);
            border-top: 1px solid var(--border);
            padding: 10px 12px;
            display: flex;
            gap: 8px;
            justify-content: center;
            backdrop-filter: blur(10px);
        }
        .btn {
            background: #1e293b;
            color: var(--cyan);
            border: 1px solid var(--cyan);
            border-radius: 6px;
            min-height: 48px;
            padding: 12px 16px;
            font-family: inherit;
            font-size: 12px;
            font-weight: 700;
            cursor: pointer;
        }
        .btn:active { background: var(--cyan); color: var(--bg); }
        @media (max-width: 768px) {
            .grid-9, .grid-12 { grid-template-columns: 1fr; }
            .btn { min-height: 48px; padding: 12px; flex: 1; }
        }
    </style>
</head>
<body>
    <header>
        <div class="brand" id="status">PANDORA_COCKPIT_WEB_V3010</div>
        <div>
            <span class="badge" id="health-pill">12/12 HEALTHY</span>
            <span id="digest-pill" style="margin-left:8px;color:var(--muted);font-size:11px;">CONNECTING...</span>
        </div>
    </header>
    <div class="sparkline-box">
        <div class="sparkline-label">
            <span>LIVE TELEMETRY SPARKLINE</span>
            <span id="sparkline-rate">100% NOMINAL</span>
        </div>
        <canvas id="sparkline" width="360" height="38"></canvas>
    </div>
    <main id="matrix" class="grid-12"></main>
    <section class="grid-9" style="margin-top:12px;">
        <div class="panel-card">
            <div class="panel-title"><span>ALWAYS-ON DOTS</span><span id="dots-count">0 DOTS</span></div>
            <div style="display:flex;gap:6px;flex-wrap:wrap;margin-bottom:8px;">
                <input id="dot-name-input" placeholder="Dot name" style="flex:1;min-width:90px;background:#0d121d;color:var(--text);border:1px solid var(--border);border-radius:4px;padding:6px;font-family:inherit;font-size:11px;">
                <input id="dot-goal-input" placeholder="Goal / task" style="flex:2;min-width:120px;background:#0d121d;color:var(--text);border:1px solid var(--border);border-radius:4px;padding:6px;font-family:inherit;font-size:11px;">
                <button class="btn" style="min-height:30px;padding:4px 10px;font-size:10px;" onclick="dotSpawn()">Spawn</button>
            </div>
            <div id="dots-list"></div>
            <div id="dots-feedback" class="metric-row" style="margin-top:6px;color:var(--cyan);"></div>
        </div>
        <div class="panel-card">
            <div class="panel-title"><span>VERTICAL PLUGINS</span><span id="plugins-count">PACKS</span></div>
            <div id="plugins-list"></div>
        </div>
        <div class="panel-card">
            <div class="panel-title"><span>GECKO HITL TOR BROWSER</span><span id="browser-pill">CHECKING...</span></div>
            <div style="display:flex;gap:6px;margin-bottom:8px;">
                <input id="browser-url-input" placeholder="https://example.com or .onion" style="flex:1;background:#0d121d;color:var(--text);border:1px solid var(--border);border-radius:4px;padding:6px;font-family:inherit;font-size:11px;">
                <button class="btn" style="min-height:30px;padding:4px 10px;font-size:10px;" onclick="browserCheckUrl()">Check</button>
            </div>
            <div id="browser-result" class="metric-row" style="color:var(--muted);">Enter URL to validate scheme, SSRF &amp; .onion v3 rules</div>
        </div>
    </section>
    <nav class="dock">
        <button class="btn" onclick="toggleLayout()">Toggle 9P / 12P</button>
        <button class="btn" onclick="runConsensus()">Swarm Consensus</button>
        <button class="btn" onclick="approvePending()">Approve Agent</button>
    </nav>
    <script>
        let currentLayout = "twelve_panel";
        const sparkData = [1.0, 1.0, 1.0, 1.0, 1.0];

        let sharedAudioCtx = null;
        function triggerHaptic(type) {
            if (navigator.vibrate) {
                if (type === "consensus") navigator.vibrate([100, 50, 100, 50, 200]);
                else navigator.vibrate(25);
            }
            try {
                if (!sharedAudioCtx) {
                    const AudioCtx = window.AudioContext || window.webkitAudioContext;
                    if (!AudioCtx) return;
                    sharedAudioCtx = new AudioCtx();
                }
                if (sharedAudioCtx.state === "suspended") {
                    sharedAudioCtx.resume().catch(() => {});
                }
                const osc = sharedAudioCtx.createOscillator();
                const gain = sharedAudioCtx.createGain();
                osc.connect(gain);
                gain.connect(sharedAudioCtx.destination);
                osc.frequency.value = type === "consensus" ? 880 : 440;
                gain.gain.setValueAtTime(0.04, sharedAudioCtx.currentTime);
                gain.gain.exponentialRampToValueAtTime(0.001, sharedAudioCtx.currentTime + 0.15);
                osc.start();
                osc.stop(sharedAudioCtx.currentTime + 0.15);
            } catch (_) {}
        }

        function updateSparkline(ratio) {
            sparkData.push(ratio);
            if (sparkData.length > 30) sparkData.shift();
            const canvas = document.getElementById("sparkline");
            if (!canvas) return;
            const ctx = canvas.getContext("2d");
            const w = canvas.width;
            const h = canvas.height;
            ctx.clearRect(0, 0, w, h);
            ctx.fillStyle = "rgba(0, 240, 255, 0.15)";
            ctx.beginPath();
            ctx.moveTo(0, h);
            const step = w / Math.max(sparkData.length - 1, 1);
            for (let i = 0; i < sparkData.length; i++) {
                const y = h - (sparkData[i] * (h - 8)) - 4;
                ctx.lineTo(i * step, y);
            }
            ctx.lineTo((sparkData.length - 1) * step, h);
            ctx.closePath();
            ctx.fill();
            ctx.strokeStyle = "#00f0ff";
            ctx.lineWidth = 2;
            ctx.beginPath();
            for (let i = 0; i < sparkData.length; i++) {
                const y = h - (sparkData[i] * (h - 8)) - 4;
                if (i === 0) ctx.moveTo(0, y);
                else ctx.lineTo(i * step, y);
            }
            ctx.stroke();
            const pct = Math.round(ratio * 100);
            document.getElementById("sparkline-rate").textContent = pct + "% NOMINAL";
        }

        function escapeHtml(val) {
            return String(val ?? "")
                .replace(/&/g, "&amp;")
                .replace(/</g, "&lt;")
                .replace(/>/g, "&gt;")
                .replace(/"/g, "&quot;")
                .replace(/'/g, "&#39;");
        }

        function renderSnapshot(snap) {
            if (!snap) return;
            currentLayout = snap.layout || currentLayout;
            const matrix = document.getElementById("matrix");
            matrix.className = currentLayout === "nine_panel" ? "grid-9" : "grid-12";
            const healthy = snap.healthy_panels ?? snap.panel_count ?? 12;
            const total = snap.panel_count || 12;
            document.getElementById("health-pill").textContent = healthy + "/" + total + " HEALTHY";
            updateSparkline(healthy / Math.max(total, 1));
            if (Array.isArray(snap.panels)) {
                matrix.innerHTML = snap.panels.map(p => {
                    const metricsHtml = p.metrics && typeof p.metrics === "object"
                        ? Object.entries(p.metrics).map(([k, v]) => `
                            <div class="metric-row"><span>${escapeHtml(k)}</span><span>${escapeHtml(v)}</span></div>
                        `).join("")
                        : "";
                    return `
                    <div class="panel-card">
                        <div class="panel-title"><span>${escapeHtml(p.title)}</span><span>${escapeHtml((p.health || "healthy").toUpperCase())}</span></div>
                        <div class="panel-headline">${escapeHtml(p.headline || "")}</div>
                        <div class="panel-metrics">${metricsHtml}</div>
                    </div>
                `;
                }).join("");
            }
        }

        async function toggleLayout() {
            triggerHaptic("tap");
            const next = currentLayout === "nine_panel" ? "twelve_panel" : "nine_panel";
            if (ws && ws.readyState === WebSocket.OPEN) {
                ws.send(JSON.stringify({action: "layout", layout: next}));
            } else {
                const res = await fetch("/api/action/layout", {
                    method: "POST",
                    headers: {"Content-Type": "application/json"},
                    body: JSON.stringify({layout: next})
                });
                if (res.ok) { const d = await res.json(); currentLayout = d.layout; }
            }
        }

        async function runConsensus() {
            triggerHaptic("consensus");
            if (ws && ws.readyState === WebSocket.OPEN) {
                ws.send(JSON.stringify({action: "consensus", threshold: 0.50, divergence: 0.45}));
            } else {
                await fetch("/api/action/consensus", {
                    method: "POST",
                    headers: {"Content-Type": "application/json"},
                    body: JSON.stringify({threshold: 0.50, divergence: 0.45})
                });
            }
        }

        async function approvePending() {
            triggerHaptic("tap");
            let targetId = "appr-live";
            try {
                const listRes = await fetch("/api/approvals?status=pending");
                if (listRes.ok) {
                    const data = await listRes.json();
                    if (Array.isArray(data.approvals) && data.approvals.length > 0) {
                        targetId = data.approvals[0].id;
                    }
                }
            } catch (_) {}
            await fetch("/api/action/approve", {
                method: "POST",
                headers: {"Content-Type": "application/json"},
                body: JSON.stringify({approval_id: targetId, allow: true, approver_id: "mobile-operator"})
            });
        }

        // Swipe gestures for Xiaomi 15 (20:9 ratio viewport)
        let touchStartX = 0;
        let touchStartY = 0;
        document.addEventListener("touchstart", e => {
            touchStartX = e.changedTouches[0].screenX;
            touchStartY = e.changedTouches[0].screenY;
        }, {passive: true});
        document.addEventListener("touchend", e => {
            const diffX = e.changedTouches[0].screenX - touchStartX;
            const diffY = e.changedTouches[0].screenY - touchStartY;
            if (Math.abs(diffX) > 60 && Math.abs(diffY) < 50) {
                toggleLayout();
            }
        }, {passive: true});

        // ============================================================================
        // Client-Side Offline Telemetry Store (IndexedDB: pandora_telemetry_db v1)
        // ============================================================================
        class TelemetryDB {
            constructor() {
                this.dbName = 'pandora_telemetry_db';
                this.version = 1;
                this.db = null;
            }
            async open() {
                if (this.db) return this.db;
                return new Promise((resolve, reject) => {
                    const req = indexedDB.open(this.dbName, this.version);
                    req.onupgradeneeded = (e) => {
                        const db = e.target.result;
                        if (!db.objectStoreNames.contains('cluster_metrics')) {
                            const store = db.createObjectStore('cluster_metrics', { keyPath: 'id' });
                            store.createIndex('timestamp', 'timestamp', { unique: false });
                            store.createIndex('node_id', 'node_id', { unique: false });
                            store.createIndex('sequence_id', 'sequence_id', { unique: true });
                        }
                        if (!db.objectStoreNames.contains('run_histories')) {
                            const store = db.createObjectStore('run_histories', { keyPath: 'run_id' });
                            store.createIndex('timestamp', 'timestamp', { unique: false });
                            store.createIndex('candidate_patch_id', 'candidate_patch_id', { unique: false });
                            store.createIndex('status', 'status', { unique: false });
                        }
                    };
                    req.onsuccess = (e) => {
                        this.db = e.target.result;
                        resolve(this.db);
                    };
                    req.onerror = (e) => reject(e.target.error);
                });
            }
            async putClusterMetric(record) {
                const db = await this.open();
                return new Promise((resolve, reject) => {
                    const tx = db.transaction(['cluster_metrics'], 'readwrite');
                    tx.objectStore('cluster_metrics').put(record);
                    tx.oncomplete = () => resolve();
                    tx.onerror = (e) => reject(e.target.error);
                });
            }
            async putClusterMetricsBatch(records) {
                if (!records || records.length === 0) return;
                const db = await this.open();
                return new Promise((resolve, reject) => {
                    const tx = db.transaction(['cluster_metrics'], 'readwrite');
                    const store = tx.objectStore('cluster_metrics');
                    for (const r of records) store.put(r);
                    tx.oncomplete = () => resolve();
                    tx.onerror = (e) => reject(e.target.error);
                });
            }
            async getLatestClusterMetric() {
                const db = await this.open();
                return new Promise((resolve, reject) => {
                    const tx = db.transaction(['cluster_metrics'], 'readonly');
                    const index = tx.objectStore('cluster_metrics').index('timestamp');
                    const req = index.openCursor(null, 'prev');
                    req.onsuccess = (e) => {
                        const cursor = e.target.result;
                        resolve(cursor ? cursor.value : null);
                    };
                    req.onerror = (e) => reject(e.target.error);
                });
            }
            async getLastSyncInfo() {
                const latest = await this.getLatestClusterMetric();
                return {
                    last_seq: latest ? (latest.sequence_id || 0) : 0,
                    last_timestamp: latest ? (latest.timestamp || 0) : 0
                };
            }
            async getRecentMetrics(limit = 30) {
                const db = await this.open();
                return new Promise((resolve, reject) => {
                    const tx = db.transaction(['cluster_metrics'], 'readonly');
                    const index = tx.objectStore('cluster_metrics').index('timestamp');
                    const req = index.openCursor(null, 'prev');
                    const results = [];
                    req.onsuccess = (e) => {
                        const cursor = e.target.result;
                        if (cursor && results.length < limit) {
                            results.push(cursor.value);
                            cursor.continue();
                        } else {
                            resolve(results.reverse());
                        }
                    };
                    req.onerror = (e) => reject(e.target.error);
                });
            }
        }

        const telemetryDb = new TelemetryDB();
        telemetryDb.open().then(async () => {
            const latest = await telemetryDb.getLatestClusterMetric();
            if (latest && !ws) {
                renderSnapshot(latest);
                document.getElementById("status").textContent = "PANDORA_COCKPIT (OFFLINE STORE)";
            }
            const recent = await telemetryDb.getRecentMetrics(30);
            if (recent && recent.length > 0) {
                sparkData.length = 0;
                for (const m of recent) {
                    sparkData.push((m.healthy_panels || 12) / Math.max(m.total_panels || 12, 1));
                }
                updateSparkline(sparkData[sparkData.length - 1]);
            }
        }).catch(() => {});

        // WebSocket with auto-reconnect, sequence synchronization, and SSE fallback
        let ws = null;
        let activeSse = null;
        let reconnectAttempts = 0;
        function closeSSE() {
            if (activeSse) {
                try { activeSse.close(); } catch (_) {}
                activeSse = null;
            }
        }
        function initWebSocket() {
            const wsProto = location.protocol === "https:" ? "wss:" : "ws:";
            const wsUrl = wsProto + "//" + location.host + "/api/ws";
            try {
                ws = new WebSocket(wsUrl);
                ws.onopen = async () => {
                    closeSSE();
                    reconnectAttempts = 0;
                    const pill = document.getElementById("digest-pill");
                    pill.textContent = "WS SYNCING...";
                    pill.style.color = "var(--cyan)";
                    try {
                        const syncInfo = await telemetryDb.getLastSyncInfo();
                        ws.send(JSON.stringify({
                            action: "sync_request",
                            since_sequence_id: syncInfo.last_seq,
                            since_timestamp_ms: syncInfo.last_timestamp,
                            client_id: "mobile-pwa"
                        }));
                    } catch (_) {}
                };
                ws.onmessage = (event) => {
                    try {
                        const msg = JSON.parse(event.data);
                        if (msg.event === "sync_response") {
                            const pill = document.getElementById("digest-pill");
                            if (msg.status === "up_to_date") {
                                pill.textContent = "WS LIVE (IN SYNC)";
                                pill.style.color = "var(--cyan)";
                            } else if (msg.status === "catch_up") {
                                pill.textContent = `WS LIVE (+${msg.missed_packets_count || (msg.records ? msg.records.length : 0)} SYNCED)`;
                                pill.style.color = "var(--emerald)";
                                if (Array.isArray(msg.records)) {
                                    const metrics = [];
                                    for (const r of msg.records) {
                                        if ((r.kind === "snapshot" || r.kind === "metric") && r.payload) {
                                            metrics.push({
                                                id: "cm_" + r.timestamp_ms + "_" + (r.payload.snapshot_digest || "snap"),
                                                sequence_id: r.sequence_id,
                                                timestamp: r.timestamp_ms,
                                                node_id: "local",
                                                healthy_panels: r.payload.healthy_panels || r.payload.panel_count || 12,
                                                total_panels: r.payload.panel_count || 12,
                                                layout: r.payload.layout || "twelve_panel",
                                                snapshot_digest: r.payload.snapshot_digest || ""
                                            });
                                        }
                                    }
                                    telemetryDb.putClusterMetricsBatch(metrics).catch(() => {});
                                }
                            } else if (msg.status === "gap_overflow") {
                                pill.textContent = "WS LIVE (RE-BASELINED)";
                                pill.style.color = "var(--amber)";
                                if (msg.latest_snapshot) renderSnapshot(msg.latest_snapshot);
                            }
                        } else if (msg.event === "telemetry") {
                            const snap = msg.snapshot || msg;
                            renderSnapshot(snap);
                            telemetryDb.putClusterMetric({
                                id: "cm_" + (msg.timestamp_ms || Date.now()) + "_" + (snap.snapshot_digest || "snap"),
                                sequence_id: msg.sequence_id || 0,
                                timestamp: msg.timestamp_ms || Date.now(),
                                node_id: "local",
                                healthy_panels: snap.healthy_panels || snap.panel_count || 12,
                                total_panels: snap.panel_count || 12,
                                layout: snap.layout || "twelve_panel",
                                snapshot_digest: snap.snapshot_digest || ""
                            }).catch(() => {});
                        } else if (msg.event === "consensus_decision") {
                            triggerHaptic("consensus");
                        } else if (msg.event === "push_alert") {
                            triggerHaptic(msg.alert?.action_data?.severity === "CRITICAL" ? "consensus" : "tap");
                        } else if (msg.event === "peer_paired") {
                            triggerHaptic("tap");
                        }
                    } catch (_) {}
                };
                ws.onclose = () => {
                    document.getElementById("digest-pill").textContent = "SSE FALLBACK";
                    document.getElementById("digest-pill").style.color = "var(--amber)";
                    initSSE();
                    reconnectAttempts++;
                    const delay = Math.min(10000, 500 * Math.pow(1.5, reconnectAttempts));
                    setTimeout(initWebSocket, delay);
                };
                ws.onerror = () => { if (ws) ws.close(); };
            } catch (e) {
                initSSE();
            }
        }

        function initSSE() {
            if (activeSse || typeof EventSource === "undefined") return;
            const es = new EventSource("/api/events");
            es.addEventListener("telemetry", e => {
                try { renderSnapshot(JSON.parse(e.data)); } catch (_) {}
            });
            es.addEventListener("consensus", () => triggerHaptic("consensus"));
            es.addEventListener("push_alert", () => triggerHaptic("consensus"));
            activeSse = es;
        }

        async function refreshDotsAndPlugins() {
            try {
                const [dotsRes, plugRes, brRes] = await Promise.all([
                    fetch("/api/dots"),
                    fetch("/api/plugins/verticals"),
                    fetch("/api/browser/status")
                ]);
                if (dotsRes.ok) {
                    const data = await dotsRes.json();
                    const dots = Array.isArray(data.dots) ? data.dots : [];
                    document.getElementById("dots-count").textContent = dots.length + " DOTS";
                    const el = document.getElementById("dots-list");
                    if (dots.length === 0) {
                        el.innerHTML = `<div class="metric-row"><span>No active Dots yet</span><span>pandora dot spawn</span></div>`;
                    } else {
                        el.innerHTML = dots.map(d => {
                            const pending = d.pending_takeover ? " [TAKEOVER]" : "";
                            return `
                            <div style="border-top:1px solid var(--border);padding:6px 0;">
                                <div class="metric-row"><strong>${escapeHtml(d.name)} (${escapeHtml(d.dot_id)})</strong><span>${escapeHtml((d.state || "").toUpperCase())}${pending}</span></div>
                                <div class="metric-row"><span>${escapeHtml(d.goal || "")}</span><span>${(d.flight_log || []).length} steps</span></div>
                                <div style="display:flex;gap:4px;flex-wrap:wrap;margin-top:4px;">
                                    <button class="btn" style="min-height:28px;padding:3px 7px;font-size:10px;" onclick="dotPause('${escapeHtml(d.dot_id)}')">Pause</button>
                                    <button class="btn" style="min-height:28px;padding:3px 7px;font-size:10px;" onclick="dotResume('${escapeHtml(d.dot_id)}')">Resume</button>
                                    <button class="btn" style="min-height:28px;padding:3px 7px;font-size:10px;" onclick="dotRedirect('${escapeHtml(d.dot_id)}')">Redirect</button>
                                    <button class="btn" style="min-height:28px;padding:3px 7px;font-size:10px;" onclick="dotApprove('${escapeHtml(d.dot_id)}')">Approve</button>
                                    <button class="btn" style="min-height:28px;padding:3px 7px;font-size:10px;" onclick="dotVerify('${escapeHtml(d.dot_id)}')">Verify Log</button>
                                </div>
                            </div>`;
                        }).join("");
                    }
                }
                if (plugRes.ok) {
                    const pdata = await plugRes.json();
                    const packs = Array.isArray(pdata.packs) ? pdata.packs : [];
                    const enabledCount = packs.filter(p => p.enabled).length;
                    const countEl = document.getElementById("plugins-count");
                    if (countEl) countEl.textContent = enabledCount + "/" + packs.length + " ON";
                    document.getElementById("plugins-list").innerHTML = packs.map(p => `
                        <div class="metric-row" style="align-items:center;border-top:1px solid var(--border);padding:4px 0;">
                            <span>${escapeHtml(p.display_name || p.pack_id)}</span>
                            <button class="btn" style="min-height:24px;padding:2px 8px;font-size:10px;border-color:${p.enabled ? "var(--emerald)" : "var(--border)"};color:${p.enabled ? "var(--emerald)" : "var(--muted)"};" onclick="pluginToggle('${escapeHtml(p.pack_id)}', ${p.enabled ? "false" : "true"})">${p.enabled ? "ENABLED" : "OFF"}</button>
                        </div>
                    `).join("");
                }
                if (brRes.ok) {
                    const bdata = await brRes.json();
                    const bin = bdata.gecko_binary ? "GECKO READY" : "SOCKS5 :" + (bdata.tor_socks_port || 9050);
                    document.getElementById("browser-pill").textContent = bin;
                }
            } catch (_) {}
        }

        function setDotsFeedback(msg, isErr) {
            const el = document.getElementById("dots-feedback");
            if (!el) return;
            el.textContent = msg;
            el.style.color = isErr ? "var(--ruby)" : "var(--emerald)";
        }

        async function dotSpawn() {
            const nameEl = document.getElementById("dot-name-input");
            const goalEl = document.getElementById("dot-goal-input");
            const name = (nameEl?.value || "").trim();
            const goal = (goalEl?.value || "").trim();
            if (!name || !goal) {
                setDotsFeedback("Enter both name and goal to spawn a Dot.", true);
                return;
            }
            triggerHaptic("tap");
            const res = await fetch("/api/dots/spawn", {
                method: "POST",
                headers: {"Content-Type": "application/json"},
                body: JSON.stringify({name, goal})
            });
            const data = await res.json().catch(() => ({}));
            if (res.ok) {
                nameEl.value = "";
                goalEl.value = "";
                setDotsFeedback("Spawned " + (data.dot?.dot_id || name), false);
            } else {
                setDotsFeedback("Spawn failed: " + (data.error || res.status), true);
            }
            refreshDotsAndPlugins();
        }

        async function dotPause(dotId) {
            triggerHaptic("tap");
            await fetch("/api/dots/pause", {
                method: "POST",
                headers: {"Content-Type": "application/json"},
                body: JSON.stringify({dot_id: dotId, reason: "cockpit-web pause"})
            });
            refreshDotsAndPlugins();
        }

        async function dotResume(dotId) {
            triggerHaptic("tap");
            const res = await fetch("/api/dots/resume", {
                method: "POST",
                headers: {"Content-Type": "application/json"},
                body: JSON.stringify({dot_id: dotId})
            });
            setDotsFeedback(res.ok ? "Resumed " + dotId : "Resume failed for " + dotId, !res.ok);
            refreshDotsAndPlugins();
        }

        async function dotRedirect(dotId) {
            const instruction = prompt("Redirect Dot '" + dotId + "' to new instruction:");
            if (!instruction) return;
            triggerHaptic("tap");
            await fetch("/api/dots/redirect", {
                method: "POST",
                headers: {"Content-Type": "application/json"},
                body: JSON.stringify({dot_id: dotId, instruction})
            });
            refreshDotsAndPlugins();
        }

        async function dotApprove(dotId) {
            triggerHaptic("consensus");
            await fetch("/api/dots/approve", {
                method: "POST",
                headers: {"Content-Type": "application/json"},
                body: JSON.stringify({dot_id: dotId})
            });
            refreshDotsAndPlugins();
        }

        async function dotVerify(dotId) {
            triggerHaptic("tap");
            const res = await fetch("/api/dots/verify", {
                method: "POST",
                headers: {"Content-Type": "application/json"},
                body: JSON.stringify({dot_id: dotId})
            });
            const data = await res.json().catch(() => ({}));
            if (res.ok) {
                setDotsFeedback(
                    dotId + " flight log: " + (data.valid ? "VERIFIED" : "TAMPERED") + " (" + (data.steps || 0) + " steps)",
                    !data.valid
                );
            } else {
                setDotsFeedback("Verify failed: " + (data.error || res.status), true);
            }
        }

        async function pluginToggle(packId, enabled) {
            triggerHaptic("tap");
            await fetch("/api/plugins/verticals/toggle", {
                method: "POST",
                headers: {"Content-Type": "application/json"},
                body: JSON.stringify({pack_id: packId, enabled})
            });
            refreshDotsAndPlugins();
        }

        async function browserCheckUrl() {
            const urlInput = document.getElementById("browser-url-input");
            const outEl = document.getElementById("browser-result");
            const rawUrl = (urlInput?.value || "").trim();
            if (!rawUrl || !outEl) return;
            triggerHaptic("tap");
            const res = await fetch("/api/browser/check-url", {
                method: "POST",
                headers: {"Content-Type": "application/json"},
                body: JSON.stringify({url: rawUrl})
            });
            const data = await res.json().catch(() => ({}));
            if (data.allowed && data.target) {
                const mode = data.target.is_onion_v3 ? "TOR .ONION v3 (HITL REQUIRED)" : "CLEARNET OK";
                outEl.textContent = mode + " → " + data.target.canonical_url;
                outEl.style.color = data.target.is_onion_v3 ? "var(--amber)" : "var(--emerald)";
            } else {
                outEl.textContent = "BLOCKED: " + (data.error || "invalid url");
                outEl.style.color = "var(--ruby)";
            }
        }

        fetch("/api/snapshot").then(r => r.json()).then(renderSnapshot).catch(() => {});
        refreshDotsAndPlugins();
        initWebSocket();

        if ("serviceWorker" in navigator) {
            window.addEventListener("load", () => {
                navigator.serviceWorker.register("/sw.js").catch(() => {});
            });
            navigator.serviceWorker.addEventListener("message", e => {
                if (e.data && e.data.type === "NAVIGATE_VIEW") {
                    if (e.data.target_view && location.hash !== e.data.target_view) {
                        location.hash = e.data.target_view;
                    }
                }
            });
        }

        if ("modelContext" in navigator && typeof navigator.modelContext.registerTool === "function") {
            const webMcpTools = [
                {
                    name: "pandora_get_snapshot",
                    description: "Fetch current Pandora Cockpit 12-panel telemetry snapshot",
                    inputSchema: { type: "object", properties: {} },
                    execute: async () => (await fetch("/api/snapshot")).json()
                },
                {
                    name: "pandora_switch_layout",
                    description: "Switch Pandora Cockpit panel layout",
                    inputSchema: { type: "object", required: ["layout"], properties: { layout: { type: "string" } } },
                    execute: async (args) => (await fetch("/api/action/layout", {
                        method: "POST",
                        headers: { "Content-Type": "application/json" },
                        body: JSON.stringify(args || {})
                    })).json()
                },
                {
                    name: "pandora_list_approvals",
                    description: "List pending Pandora approvals awaiting operator decision",
                    inputSchema: { type: "object", properties: { status: { type: "string" } } },
                    execute: async (args) => (await fetch("/api/approvals?status=" + encodeURIComponent((args && args.status) || "pending"))).json()
                },
                {
                    name: "pandora_approve_proposal",
                    description: "Approve or reject a pending Pandora proposal",
                    inputSchema: { type: "object", required: ["approval_id", "allow"], properties: { approval_id: { type: "string" }, allow: { type: "boolean" }, approver_id: { type: "string" } } },
                    execute: async (args) => (await fetch("/api/action/approve", {
                        method: "POST",
                        headers: { "Content-Type": "application/json" },
                        body: JSON.stringify(args || {})
                    })).json()
                }
            ];
            for (const t of webMcpTools) {
                try { navigator.modelContext.registerTool(t); } catch (_) {}
            }
        }
    </script>
</body>
</html>"##;

/// Embedded PWA manifest JSON for standalone mobile installation.
pub const PWA_MANIFEST_JSON: &str = r##"{
  "id": "/pandora-cockpit-web",
  "name": "AGENT-PANDORA Mobile Cockpit",
  "short_name": "Pandora",
  "start_url": "/?source=pwa",
  "scope": "/",
  "display": "standalone",
  "display_override": ["window-controls-overlay", "standalone", "minimal-ui"],
  "orientation": "any",
  "background_color": "#0a0d14",
  "theme_color": "#00f0ff",
  "categories": ["utilities", "developer", "productivity"],
  "description": "Real-time Autonomous Cockpit, Byzantine Swarm Telemetry, Offline Sync & Mobile Controls",
  "icons": [
    {
      "src": "data:image/svg+xml,<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 192 192'><rect width='192' height='192' rx='38' fill='%230a0d14'/><circle cx='96' cy='96' r='68' fill='none' stroke='%2300f0ff' stroke-width='14'/><polygon points='96,44 140,124 52,124' fill='none' stroke='%2310b981' stroke-width='10' stroke-linejoin='round'/><circle cx='96' cy='96' r='14' fill='%2300f0ff'/></svg>",
      "sizes": "192x192",
      "type": "image/svg+xml",
      "purpose": "any maskable"
    },
    {
      "src": "data:image/svg+xml,<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 512 512'><rect width='512' height='512' rx='100' fill='%230a0d14'/><circle cx='256' cy='256' r='180' fill='none' stroke='%2300f0ff' stroke-width='36'/><polygon points='256,120 376,330 136,330' fill='none' stroke='%2310b981' stroke-width='28' stroke-linejoin='round'/><circle cx='256' cy='256' r='38' fill='%2300f0ff'/></svg>",
      "sizes": "512x512",
      "type": "image/svg+xml",
      "purpose": "any maskable"
    }
  ],
  "shortcuts": [
    {
      "name": "Toggle Layout",
      "short_name": "Layout",
      "description": "Switch between 9-panel and 12-panel cockpit view",
      "url": "/?action=layout",
      "icons": [{ "src": "data:image/svg+xml,<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 96 96'><rect width='96' height='96' rx='20' fill='%23121824'/><rect x='20' y='20' width='24' height='24' fill='%2300f0ff'/><rect x='52' y='20' width='24' height='24' fill='%2300f0ff'/><rect x='20' y='52' width='24' height='24' fill='%2300f0ff'/><rect x='52' y='52' width='24' height='24' fill='%2300f0ff'/></svg>", "sizes": "96x96" }]
    },
    {
      "name": "Trigger Swarm Consensus",
      "short_name": "Consensus",
      "description": "Trigger Theorem 43 Byzantine consensus resolution",
      "url": "/?action=consensus",
      "icons": [{ "src": "data:image/svg+xml,<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 96 96'><rect width='96' height='96' rx='20' fill='%23121824'/><polygon points='48,16 78,76 18,76' fill='none' stroke='%2310b981' stroke-width='8'/></svg>", "sizes": "96x96" }]
    }
  ]
}"##;

/// Embedded offline Service Worker with dual caching and Web Push notifications.
pub const SERVICE_WORKER_JS: &str = r#"const CACHE_NAME = 'pandora-cockpit-v3.0.10';
const CACHE_STATIC = CACHE_NAME;
const CACHE_TELEMETRY = 'pandora-telemetry-v3.0.10';
const STATIC_ASSETS = ['/', '/index.html', '/manifest.webmanifest'];

self.addEventListener('install', (event) => {
    event.waitUntil(
        caches.open(CACHE_STATIC).then((cache) => cache.addAll(STATIC_ASSETS))
    );
    self.skipWaiting();
});

self.addEventListener('activate', (event) => {
    event.waitUntil(
        caches.keys().then((keys) =>
            Promise.all(
                keys.filter((k) => k !== CACHE_STATIC && k !== CACHE_TELEMETRY).map((k) => caches.delete(k))
            )
        )
    );
    self.clients.claim();
});

self.addEventListener('fetch', (event) => {
    const url = new URL(event.request.url);

    // 1. Dynamic Telemetry Fallback (Network-First with Dynamic Cache Fallback)
    if (url.pathname === '/api/snapshot' || url.pathname === '/api/status') {
        event.respondWith(
            fetch(event.request)
                .then((networkResp) => {
                    if (networkResp && networkResp.status === 200) {
                        const copy = networkResp.clone();
                        caches.open(CACHE_TELEMETRY).then((cache) => cache.put(event.request, copy));
                    }
                    return networkResp;
                })
                .catch(() => {
                    return caches.match(event.request).then((cached) => {
                        if (cached) return cached;
                        const fallbackSnapshot = {
                            status: "offline_cached",
                            layout: "twelve_panel",
                            panel_count: 12,
                            healthy_panels: 12,
                            degraded_panels: 0,
                            critical_panels: 0,
                            active_external_agents: 0,
                            panels: [],
                            timestamp_ms: Date.now(),
                            snapshot_digest: "PANDORA_COCKPIT_V1:OFFLINE_FALLBACK"
                        };
                        return new Response(JSON.stringify(fallbackSnapshot), {
                            headers: { 'Content-Type': 'application/json', 'X-Pandora-Offline': 'true' }
                        });
                    });
                })
        );
        return;
    }

    // 2. Action endpoints & streaming (Network-only)
    if (url.pathname.startsWith('/api/action/') || url.pathname.startsWith('/api/pair/') || url.pathname.startsWith('/api/push/')) {
        event.respondWith(
            fetch(event.request).catch(() => new Response(JSON.stringify({ status: 'offline', error: 'network_unavailable' }), {
                headers: { 'Content-Type': 'application/json' }
            }))
        );
        return;
    }

    // 3. Static App Shell (Cache-First)
    event.respondWith(
        caches.match(event.request).then((cached) => {
            if (cached) return cached;
            return fetch(event.request).then((networkResp) => {
                if (networkResp && networkResp.status === 200) {
                    const copy = networkResp.clone();
                    caches.open(CACHE_STATIC).then((cache) => cache.put(event.request, copy));
                }
                return networkResp;
            });
        })
    );
});

// ============================================================================
// Web Push Notifications & Click Handling (Milestone M3)
// ============================================================================

self.addEventListener('push', (event) => {
    let payload = {};
    if (event.data) {
        try {
            payload = event.data.json();
        } catch (_) {
            payload = {
                title: 'AGENT-PANDORA Alert',
                body: event.data.text()
            };
        }
    } else {
        payload = {
            title: 'AGENT-PANDORA Alert',
            body: 'Runtime telemetry event received'
        };
    }

    const title = payload.title || 'AGENT-PANDORA Alert';
    const severity = payload.action_data?.severity || (payload.alert_type === 'byzantine_equivocation' ? 'CRITICAL' : 'INFO');

    // Vibration pattern calibrated for Xiaomi 15 and mobile devices
    let vibratePattern = [100, 50, 100];
    if (severity === 'CRITICAL') {
        vibratePattern = [200, 100, 200, 100, 400];
    } else if (severity === 'HIGH') {
        vibratePattern = [150, 80, 150];
    }

    const options = {
        body: payload.body || 'Alert from autonomous runtime',
        icon: payload.icon || 'data:image/svg+xml,<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100"><circle cx="50" cy="50" r="45" fill="%230a0d14" stroke="%2300f0ff" stroke-width="6"/><text x="50" y="62" font-size="40" text-anchor="middle" fill="%2300f0ff">P</text></svg>',
        badge: payload.badge || 'data:image/svg+xml,<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100"><circle cx="50" cy="50" r="45" fill="%2300f0ff"/></svg>',
        tag: payload.tag || ('pandora-alert-' + (payload.timestamp_ms || Date.now())),
        renotify: true,
        vibrate: vibratePattern,
        timestamp: payload.timestamp_ms || Date.now(),
        data: {
            url: payload.action_data?.target_view || '/',
            alert_id: payload.action_data?.alert_id || '',
            digest: payload.cryptographic_digest || '',
            alert_type: payload.alert_type || '',
            severity: severity,
            metadata: payload.action_data?.metadata || {}
        },
        actions: [
            { action: 'open_dashboard', title: 'Open View' },
            { action: 'dismiss', title: 'Dismiss' }
        ]
    };

    event.waitUntil(
        self.registration.showNotification(title, options)
    );
});

self.addEventListener('notificationclick', (event) => {
    event.notification.close();

    if (event.action === 'dismiss') {
        return;
    }

    const targetUrl = event.notification.data?.url || '/';

    event.waitUntil(
        clients.matchAll({ type: 'window', includeUncontrolled: true }).then((windowClients) => {
            for (let client of windowClients) {
                if (client.url && 'focus' in client) {
                    client.postMessage({
                        type: 'NAVIGATE_VIEW',
                        target_view: targetUrl,
                        alert_data: event.notification.data
                    });
                    if ('navigate' in client) {
                        try { client.navigate(targetUrl); } catch (_) {}
                    }
                    return client.focus();
                }
            }
            if (clients.openWindow) {
                return clients.openWindow(targetUrl);
            }
        })
    );
});"#;
