#![forbid(unsafe_code)]

pub const DASHBOARD_HTML: &str = r##"<!DOCTYPE html>
<html lang="en">
<head>
    <meta charset="utf-8">
    <meta name="viewport" content="width=device-width, initial-scale=1.0, viewport-fit=cover">
    <meta name="apple-mobile-web-app-capable" content="yes">
    <meta name="apple-mobile-web-app-status-bar-style" content="black-translucent">
    <meta name="theme-color" content="#0b0c10">
    <link rel="manifest" href="/manifest.webmanifest">
    <title>AGENT-PANDORA Cockpit Web v3.0.10</title>
    <style>
        :root {
            --bg: #0b0c10;
            --surface: #13161d;
            --surface-well: #0f1117;
            --surface-hover: #1a1e28;
            --border: rgba(255, 255, 255, 0.08);
            --border-strong: rgba(255, 255, 255, 0.14);
            --accent: #3b82f6;
            --accent-soft: rgba(59, 130, 246, 0.14);
            --ok: #10b981;
            --ok-soft: rgba(16, 185, 129, 0.14);
            --amber: #f59e0b;
            --amber-soft: rgba(245, 158, 11, 0.14);
            --danger: #ef4444;
            --danger-soft: rgba(239, 68, 68, 0.14);
            --text: #f3f4f6;
            --text-secondary: #a1a1aa;
            --muted: #71717a;
            --shadow: 0 12px 32px rgba(0, 0, 0, 0.36);
            --font-sans: ui-sans-serif, system-ui, -apple-system, "Segoe UI", Roboto, sans-serif;
            --font-mono: ui-monospace, "SF Mono", Monaco, "Cascadia Code", "Roboto Mono", Consolas, monospace;
        }
        [data-theme="light"] {
            --bg: #f5f5f4;
            --surface: #ffffff;
            --surface-well: #fafaf9;
            --surface-hover: #f0f0ee;
            --border: rgba(0, 0, 0, 0.09);
            --border-strong: rgba(0, 0, 0, 0.16);
            --accent: #2563eb;
            --accent-soft: rgba(37, 99, 235, 0.10);
            --ok: #059669;
            --ok-soft: rgba(5, 150, 105, 0.10);
            --amber: #d97706;
            --amber-soft: rgba(217, 119, 6, 0.10);
            --danger: #dc2626;
            --danger-soft: rgba(220, 38, 38, 0.10);
            --text: #18181b;
            --text-secondary: #52525b;
            --muted: #71717a;
            --shadow: 0 10px 26px rgba(0, 0, 0, 0.10);
        }
        * { box-sizing: border-box; }
        body {
            margin: 0;
            padding: max(14px, env(safe-area-inset-top, 14px)) 16px max(96px, env(safe-area-inset-bottom, 96px)) 16px;
            background: var(--bg);
            color: var(--text);
            font-family: var(--font-sans);
            font-size: 13.5px;
            line-height: 1.45;
        }
        .shell {
            max-width: 1320px;
            margin: 0 auto;
        }
        .offline-banner {
            margin-bottom: 12px;
            padding: 8px 12px;
            border-radius: 8px;
            background: var(--amber-soft);
            color: var(--amber);
            border: 1px solid rgba(245, 158, 11, 0.35);
            font-size: 12px;
            font-weight: 500;
        }
        .offline-banner[hidden] { display: none; }
        header.topbar {
            display: flex;
            flex-wrap: wrap;
            justify-content: space-between;
            align-items: center;
            gap: 10px;
            padding: 12px 16px;
            background: var(--surface);
            border: 1px solid var(--border);
            border-radius: 12px;
            margin-bottom: 12px;
        }
        .brand-group {
            display: flex;
            align-items: center;
            gap: 10px;
            min-width: 0;
        }
        .brand-mark {
            width: 28px;
            height: 28px;
            border-radius: 8px;
            background: var(--accent-soft);
            color: var(--accent);
            display: grid;
            place-items: center;
            font-weight: 700;
            font-family: var(--font-mono);
            font-size: 13px;
            flex-shrink: 0;
        }
        .brand-stack {
            display: flex;
            flex-direction: column;
            min-width: 0;
        }
        .brand-title {
            font-size: 14px;
            font-weight: 600;
            color: var(--text);
            letter-spacing: -0.01em;
        }
        .brand-sub {
            font-family: var(--font-mono);
            font-size: 10.5px;
            color: var(--muted);
            white-space: nowrap;
            overflow: hidden;
            text-overflow: ellipsis;
        }
        .topbar-right {
            display: flex;
            align-items: center;
            gap: 8px;
            flex-wrap: wrap;
        }
        .pill {
            display: inline-flex;
            align-items: center;
            gap: 6px;
            padding: 4px 9px;
            border-radius: 6px;
            font-size: 11px;
            font-weight: 600;
            font-family: var(--font-mono);
            font-variant-numeric: tabular-nums;
            background: var(--surface-well);
            color: var(--text-secondary);
            border: 1px solid var(--border);
            white-space: nowrap;
        }
        .pill.ok { background: var(--ok-soft); color: var(--ok); border-color: rgba(16, 185, 129, 0.28); }
        .pill.warn { background: var(--amber-soft); color: var(--amber); border-color: rgba(245, 158, 11, 0.30); }
        .pill.accent { background: var(--accent-soft); color: var(--accent); border-color: rgba(59, 130, 246, 0.28); }
        .pill.err { background: var(--danger-soft); color: var(--danger); border-color: rgba(239, 68, 68, 0.30); }
        .status-dot {
            width: 7px;
            height: 7px;
            border-radius: 50%;
            background: var(--muted);
            flex-shrink: 0;
        }
        .status-dot.ok { background: var(--ok); }
        .status-dot.accent { background: var(--accent); }
        .status-dot.amber { background: var(--amber); }
        .kpi-strip {
            display: grid;
            grid-template-columns: repeat(4, minmax(0, 1fr));
            gap: 10px;
            margin-bottom: 12px;
        }
        .kpi-card {
            background: var(--surface);
            border: 1px solid var(--border);
            border-radius: 10px;
            padding: 12px 14px;
            display: flex;
            flex-direction: column;
            gap: 5px;
        }
        .kpi-label {
            display: inline-flex;
            align-items: center;
            gap: 6px;
            font-size: 11px;
            font-weight: 500;
            color: var(--text-secondary);
        }
        .kpi-value {
            font-family: var(--font-mono);
            font-size: 20px;
            font-weight: 600;
            font-variant-numeric: tabular-nums;
            color: var(--text);
        }
        .kpi-value.compact {
            font-size: 13px;
            line-height: 1.5;
            overflow: hidden;
            text-overflow: ellipsis;
            white-space: nowrap;
        }
        .sparkline-box {
            margin-bottom: 12px;
            padding: 12px 14px;
            background: var(--surface);
            border: 1px solid var(--border);
            border-radius: 10px;
        }
        .sparkline-label {
            font-size: 11px;
            font-weight: 500;
            color: var(--text-secondary);
            margin-bottom: 8px;
            display: flex;
            justify-content: space-between;
            align-items: center;
            gap: 8px;
            font-family: var(--font-mono);
        }
        canvas#sparkline {
            width: 100%;
            height: 56px;
            display: block;
            border-radius: 6px;
            background: var(--surface-well);
        }
        .toolbar {
            display: flex;
            flex-wrap: wrap;
            align-items: center;
            justify-content: space-between;
            gap: 8px;
            margin-bottom: 10px;
        }
        .toolbar-group {
            display: flex;
            align-items: center;
            gap: 6px;
            flex-wrap: wrap;
            flex: 1;
        }
        .toolbar-right {
            display: flex;
            align-items: center;
            gap: 6px;
            flex-wrap: wrap;
        }
        .input {
            background: var(--surface-well);
            color: var(--text);
            border: 1px solid var(--border-strong);
            border-radius: 8px;
            padding: 7px 10px;
            font-family: var(--font-sans);
            font-size: 12.5px;
            outline: none;
            transition: border-color 140ms ease;
        }
        .input:focus { border-color: var(--accent); }
        .input-search { min-width: 190px; flex: 1; max-width: 300px; }
        .input-sm { flex: 1; min-width: 100px; }
        .input-lg { flex: 2; min-width: 150px; }
        .input-invalid { border-color: var(--danger) !important; }
        .segmented {
            display: inline-flex;
            padding: 2px;
            border-radius: 8px;
            background: var(--surface-well);
            border: 1px solid var(--border);
        }
        .seg-btn {
            background: transparent;
            color: var(--text-secondary);
            border: none;
            border-radius: 6px;
            padding: 5px 10px;
            font-family: var(--font-mono);
            font-size: 11px;
            font-weight: 600;
            cursor: pointer;
            transition: background 130ms ease, color 130ms ease;
        }
        .seg-btn:hover { color: var(--text); }
        .seg-btn.active {
            background: var(--surface-hover);
            color: var(--text);
        }
        .filter-pill {
            background: var(--surface);
            color: var(--text-secondary);
            border: 1px solid var(--border);
            border-radius: 7px;
            padding: 5px 10px;
            font-size: 11.5px;
            font-weight: 500;
            cursor: pointer;
            transition: background 130ms ease, color 130ms ease, border-color 130ms ease;
        }
        .filter-pill:hover { background: var(--surface-hover); color: var(--text); }
        .filter-pill.active {
            background: var(--accent-soft);
            color: var(--accent);
            border-color: rgba(59, 130, 246, 0.30);
            font-weight: 600;
        }
        .grid-9 {
            display: grid;
            grid-template-columns: repeat(3, minmax(0, 1fr));
            gap: 10px;
        }
        .grid-12 {
            display: grid;
            grid-template-columns: repeat(4, minmax(0, 1fr));
            gap: 10px;
        }
        .ops-section {
            margin-top: 12px;
        }
        .panel-card {
            background: var(--surface);
            border: 1px solid var(--border);
            border-radius: 10px;
            padding: 13px;
            transition: border-color 150ms ease, background 150ms ease;
            min-width: 0;
        }
        .panel-card:hover { border-color: var(--border-strong); }
        .panel-title {
            display: flex;
            justify-content: space-between;
            align-items: center;
            gap: 8px;
            font-size: 12.5px;
            font-weight: 600;
            color: var(--text);
            margin-bottom: 6px;
        }
        .panel-title > span:first-child {
            overflow: hidden;
            text-overflow: ellipsis;
            white-space: nowrap;
        }
        .panel-health-tag {
            font-family: var(--font-mono);
            font-size: 10px;
            font-weight: 600;
            padding: 2px 6px;
            border-radius: 5px;
            background: var(--ok-soft);
            color: var(--ok);
            white-space: nowrap;
            flex-shrink: 0;
        }
        .panel-health-tag.warn { background: var(--amber-soft); color: var(--amber); }
        .panel-headline { color: var(--text-secondary); margin-bottom: 8px; font-size: 12px; }
        .panel-metrics {
            border-top: 1px solid var(--border);
            padding-top: 6px;
            display: flex;
            flex-direction: column;
            gap: 3px;
        }
        .metric-row {
            display: flex;
            justify-content: space-between;
            align-items: center;
            gap: 8px;
            color: var(--muted);
            font-size: 11px;
            font-family: var(--font-mono);
            font-variant-numeric: tabular-nums;
            padding: 2px 0;
        }
        .metric-row span:last-child { color: var(--text-secondary); }
        .form-row {
            display: flex;
            gap: 6px;
            flex-wrap: wrap;
            margin-bottom: 6px;
        }
        .field-error {
            font-size: 11.5px;
            color: var(--danger);
            margin-bottom: 6px;
        }
        .field-error:empty { display: none; }
        .feedback-line {
            margin-top: 6px;
            font-size: 11.5px;
            font-family: var(--font-mono);
            color: var(--muted);
            word-break: break-word;
        }
        .feedback-line.ok { color: var(--ok); }
        .feedback-line.warn { color: var(--amber); }
        .feedback-line.err { color: var(--danger); }
        .dot-row {
            border-top: 1px solid var(--border);
            padding: 8px 0;
            display: flex;
            flex-direction: column;
            gap: 4px;
        }
        .dot-row.takeover { border-left: 2px solid var(--amber); padding-left: 8px; }
        .dot-actions {
            display: flex;
            gap: 4px;
            flex-wrap: wrap;
            margin-top: 4px;
        }
        .plugin-row {
            border-top: 1px solid var(--border);
            padding: 6px 0;
        }
        .plugin-chip {
            background: var(--surface-well);
            color: var(--text-secondary);
            border: 1px solid var(--border-strong);
            border-radius: 6px;
            padding: 3px 9px;
            font-family: var(--font-mono);
            font-size: 10.5px;
            font-weight: 600;
            cursor: pointer;
            transition: background 130ms ease, color 130ms ease, border-color 130ms ease;
        }
        .plugin-chip.enabled {
            background: var(--ok-soft);
            color: var(--ok);
            border-color: rgba(16, 185, 129, 0.35);
        }
        .sanitize-details {
            margin-top: 10px;
        }
        .sanitize-details summary {
            cursor: pointer;
            font-size: 12px;
            color: var(--text-secondary);
            user-select: none;
            padding: 3px 0;
        }
        .sanitize-box {
            display: flex;
            flex-direction: column;
            gap: 6px;
            margin-top: 6px;
        }
        .sanitize-textarea {
            width: 100%;
            min-height: 62px;
            font-family: var(--font-mono);
            font-size: 11.5px;
            resize: vertical;
        }
        .sanitize-output {
            margin: 0;
            padding: 8px 10px;
            border-radius: 6px;
            background: var(--surface-well);
            border: 1px solid var(--border);
            font-family: var(--font-mono);
            font-size: 11px;
            color: var(--text-secondary);
            white-space: pre-wrap;
            max-height: 110px;
            overflow-y: auto;
        }
        .btn {
            background: var(--surface-hover);
            color: var(--text);
            border: 1px solid var(--border-strong);
            border-radius: 8px;
            padding: 7px 12px;
            font-family: var(--font-sans);
            font-size: 12px;
            font-weight: 500;
            cursor: pointer;
            transition: background 130ms ease, border-color 130ms ease;
        }
        .btn:hover { background: var(--surface-well); }
        .btn-primary {
            background: var(--accent);
            color: #ffffff;
            border-color: var(--accent);
        }
        .btn-primary:hover {
            background: var(--accent);
            color: #ffffff;
            border-color: var(--accent);
            filter: brightness(1.08);
        }
        .btn-sm {
            padding: 5px 10px;
            font-size: 11.5px;
            border-radius: 6px;
        }
        .btn-xs {
            padding: 3px 8px;
            font-size: 10.5px;
            border-radius: 5px;
        }
        .empty-state {
            grid-column: 1 / -1;
            padding: 18px;
            border-radius: 10px;
            background: var(--surface);
            border: 1px dashed var(--border-strong);
            text-align: center;
            color: var(--muted);
            font-size: 12.5px;
        }
        .error-boundary-card {
            display: flex;
            align-items: center;
            justify-content: space-between;
            gap: 10px;
            padding: 10px 12px;
            border-radius: 8px;
            background: var(--surface-well);
            border: 1px solid var(--border);
            border-left: 3px solid var(--danger);
            color: var(--text-secondary);
            font-size: 12px;
        }
        .local-err-details {
            margin-top: 12px;
            background: var(--surface);
            border: 1px solid var(--border);
            border-radius: 10px;
            padding: 10px 14px;
        }
        .local-err-details summary {
            cursor: pointer;
            font-size: 12px;
            font-weight: 600;
            color: var(--text-secondary);
            user-select: none;
        }
        .local-err-controls {
            margin-top: 8px;
            display: flex;
            justify-content: flex-end;
        }
        .local-err-list {
            margin-top: 8px;
            display: flex;
            flex-direction: column;
            gap: 6px;
            max-height: 180px;
            overflow-y: auto;
        }
        .local-err-item {
            padding: 6px 8px;
            border-radius: 6px;
            background: var(--surface-well);
            border: 1px solid var(--border);
            font-family: var(--font-mono);
            font-size: 11px;
            color: var(--text-secondary);
            word-break: break-word;
        }
        .local-err-item strong { color: var(--danger); margin-right: 6px; }
        .dock-wrap {
            position: fixed;
            bottom: max(14px, env(safe-area-inset-bottom, 14px));
            left: 0;
            right: 0;
            display: flex;
            justify-content: center;
            pointer-events: none;
            padding: 0 12px;
            z-index: 900;
        }
        .dock {
            pointer-events: auto;
            background: var(--surface);
            border: 1px solid var(--border-strong);
            border-radius: 12px;
            padding: 6px;
            display: flex;
            gap: 6px;
            box-shadow: var(--shadow);
        }
        .dock .btn { min-height: 40px; padding: 8px 14px; font-weight: 600; }
        dialog.modal {
            background: var(--surface);
            color: var(--text);
            border: 1px solid var(--border-strong);
            border-radius: 12px;
            padding: 18px 20px;
            width: min(420px, 92vw);
            box-shadow: var(--shadow);
        }
        dialog.modal::backdrop { background: rgba(0, 0, 0, 0.56); }
        dialog.modal h3 { margin: 0 0 8px; font-size: 15px; }
        dialog.modal p { margin: 0 0 10px; color: var(--text-secondary); font-size: 12.5px; }
        .modal-input { width: 100%; }
        .modal-actions {
            display: flex;
            justify-content: flex-end;
            gap: 8px;
            margin-top: 12px;
        }
        .toast-region {
            position: fixed;
            right: 16px;
            bottom: 76px;
            z-index: 1200;
            display: flex;
            flex-direction: column;
            gap: 8px;
            pointer-events: none;
        }
        .toast {
            pointer-events: auto;
            display: flex;
            align-items: center;
            gap: 10px;
            background: var(--surface);
            color: var(--text);
            border: 1px solid var(--border-strong);
            border-radius: 8px;
            padding: 8px 12px;
            font-size: 12px;
            box-shadow: var(--shadow);
        }
        .toast.error { border-color: rgba(239, 68, 68, 0.55); color: var(--danger); }
        .toast-action {
            background: var(--accent-soft);
            color: var(--accent);
            border: 1px solid rgba(59, 130, 246, 0.30);
            border-radius: 5px;
            padding: 2px 8px;
            font-size: 11px;
            font-weight: 600;
            cursor: pointer;
        }
        .muted-text { color: var(--muted); font-size: 12px; }
        @media (max-width: 980px) {
            .grid-12 { grid-template-columns: repeat(2, minmax(0, 1fr)); }
            .grid-9 { grid-template-columns: repeat(2, minmax(0, 1fr)); }
        }
        @media (max-width: 768px) {
            .kpi-strip { grid-template-columns: repeat(2, minmax(0, 1fr)); }
            .grid-9, .grid-12 { grid-template-columns: 1fr; }
            .dock { width: 100%; }
            .dock .btn { flex: 1; padding: 8px 8px; font-size: 11.5px; min-height: 48px; }
        }
        @media (prefers-reduced-motion: reduce) {
            .panel-card, .btn, .seg-btn, .filter-pill, .plugin-chip, .input { transition: none; }
        }
    </style>
</head>
<body>
    <div class="shell">
        <div id="offline-banner" class="offline-banner" role="status" hidden>Offline mode — showing cached telemetry until connection returns.</div>

        <header class="topbar">
            <div class="brand-group">
                <div class="brand-mark" aria-hidden="true">P</div>
                <div class="brand-stack">
                    <span class="brand-title">Pandora Cockpit</span>
                    <span class="brand-sub" id="status">PANDORA_COCKPIT_WEB_V3010</span>
                </div>
            </div>
            <div class="topbar-right">
                <span class="pill ok" id="health-pill">12/12 HEALTHY</span>
                <span class="pill" id="digest-pill">CONNECTING...</span>
                <span class="pill" id="cockpit-p95-pill" title="Local p95 HTTP latency">p95 —ms</span>
                <button class="btn btn-sm" id="theme-toggle-btn" type="button" title="Toggle Dark/Light theme">Light</button>
            </div>
        </header>

        <section class="kpi-strip" aria-label="Summary Metrics">
            <div class="kpi-card">
                <span class="kpi-label"><span class="status-dot ok"></span>Healthy Panels</span>
                <strong class="kpi-value" id="kpi-healthy">—</strong>
            </div>
            <div class="kpi-card">
                <span class="kpi-label"><span class="status-dot accent"></span>Total Panels</span>
                <strong class="kpi-value" id="kpi-total">—</strong>
            </div>
            <div class="kpi-card">
                <span class="kpi-label"><span class="status-dot amber"></span>Active Dots</span>
                <strong class="kpi-value" id="kpi-dots">0</strong>
            </div>
            <div class="kpi-card">
                <span class="kpi-label"><span class="status-dot ok"></span>Link State</span>
                <strong class="kpi-value compact" id="kpi-link">CONNECTING</strong>
            </div>
        </section>

        <div class="sparkline-box">
            <div class="sparkline-label">
                <span>LIVE TELEMETRY SPARKLINE</span>
                <span id="sparkline-rate">100% NOMINAL</span>
            </div>
            <canvas id="sparkline" width="720" height="56"></canvas>
        </div>

        <div class="toolbar">
            <div class="toolbar-group">
                <input id="panel-search-input" class="input input-search" type="search" placeholder="Filter telemetry panels…" aria-label="Filter telemetry panels">
                <button class="filter-pill active" type="button" data-panel-filter="all">All</button>
                <button class="filter-pill" type="button" data-panel-filter="healthy">Healthy</button>
                <button class="filter-pill" type="button" data-panel-filter="attention">Attention</button>
            </div>
            <div class="toolbar-right">
                <div class="segmented" role="group" aria-label="Panel layout">
                    <button class="seg-btn" id="seg-9p" type="button" data-layout="nine_panel">9P</button>
                    <button class="seg-btn active" id="seg-12p" type="button" data-layout="twelve_panel">12P</button>
                </div>
            </div>
        </div>

        <main id="matrix" class="grid-12" aria-live="polite"></main>

        <section class="grid-9 ops-section" aria-label="Operations Deck">
            <div class="panel-card">
                <div class="panel-title"><span>Always-On Dots</span><span class="pill" id="dots-count">0 DOTS</span></div>
                <div class="form-row">
                    <input id="dot-name-input" class="input input-sm" placeholder="Dot name">
                    <input id="dot-goal-input" class="input input-lg" placeholder="Goal / task">
                    <button class="btn btn-primary btn-sm" id="dot-spawn-btn" type="button">Spawn</button>
                </div>
                <div id="dot-form-error" class="field-error" role="alert" aria-live="polite"></div>
                <div id="dots-list"></div>
                <div id="dots-feedback" class="feedback-line" aria-live="polite"></div>
            </div>

            <div class="panel-card">
                <div class="panel-title"><span>Vertical Plugins</span><span class="pill" id="plugins-count">PACKS</span></div>
                <div id="plugins-list"></div>
            </div>

            <div class="panel-card">
                <div class="panel-title"><span>Gecko HITL Tor Browser</span><span class="pill" id="browser-pill">CHECKING...</span></div>
                <div class="form-row">
                    <input id="browser-url-input" class="input input-lg" placeholder="https://example.com or .onion">
                    <button class="btn btn-sm" id="browser-check-btn" type="button">Check</button>
                </div>
                <div id="browser-url-error" class="field-error" role="alert" aria-live="polite"></div>
                <div id="browser-result" class="feedback-line" aria-live="polite">Enter URL to validate scheme, SSRF &amp; .onion v3 rules</div>
                <details class="sanitize-details">
                    <summary>HTML Sanitizer quick-check</summary>
                    <div class="sanitize-box">
                        <textarea id="sanitize-html-input" class="input sanitize-textarea" placeholder="<p>Hello</p><script>alert(1)</script>"></textarea>
                        <div>
                            <button class="btn btn-sm" id="sanitize-html-btn" type="button">Sanitize HTML</button>
                        </div>
                        <pre id="sanitize-html-output" class="sanitize-output">Sanitized output appears here.</pre>
                    </div>
                </details>
            </div>

            <div class="panel-card">
                <div class="panel-title"><span>Reliability &amp; Defense Matrix</span><span class="pill" id="reliability-pill">SYNCING</span></div>
                <div id="reliability-metrics" class="metric-list">
                    <div class="metric-row"><span>MOP Entropy Gate</span><span>H* = 1.711 bits</span></div>
                    <div class="metric-row"><span>SANJAY Defensive Layer</span><span id="sanjay-count-val">-- / 28</span></div>
                    <div class="metric-row"><span>PANOPTIKON Suite</span><span id="panoptikon-count-val">-- / 31</span></div>
                    <div class="metric-row"><span>GORGON Scan Trend</span><span id="gorgon-trend-val">--</span></div>
                    <div class="metric-row"><span>Pinned Invariants</span><span id="panoptikon-pins-val">--</span></div>
                    <div class="metric-row"><span>B.O.P. Zero-Trust Bus</span><span id="sanjay-bus-val">--</span></div>
                </div>
                <div class="dot-actions">
                    <button class="btn btn-xs" id="reliability-refresh-btn" type="button">Refresh Telemetry</button>
                </div>
                <details class="sanitize-details">
                    <summary>Babel Engine Normalizer (45+ Languages)</summary>
                    <div class="form-row">
                        <input id="babel-text-input" class="input input-lg" placeholder="Thamo status dekh / রুকো এবং দেখো">
                        <button class="btn btn-sm" id="babel-normalize-btn" type="button">Normalize</button>
                    </div>
                    <div id="babel-output" class="feedback-line" aria-live="polite">Enter Indic, Banglish, Hinglish, or multilingual command</div>
                </details>
                <details class="sanitize-details">
                    <summary>PAFM Cascade &amp; Settling Probe</summary>
                    <div class="form-row">
                        <input id="pafm-impaired-input" class="input input-sm" type="number" min="0" max="28" value="12" aria-label="Impaired module count">
                        <button class="btn btn-sm" id="pafm-probe-btn" type="button">Check PAFM</button>
                        <button class="btn btn-sm" id="settling-probe-btn" type="button">Test Settling</button>
                    </div>
                    <div id="pafm-settling-output" class="feedback-line" aria-live="polite">Simulate 40% PAFM cascade or 2-cycle state settling</div>
                </details>
            </div>
        </section>

        <details class="local-err-details">
            <summary>Local Error Diagnostics (<span id="local-error-count">0</span>)</summary>
            <div class="local-err-controls">
                <button class="btn btn-xs" id="clear-errors-btn" type="button">Clear</button>
            </div>
            <div id="local-error-list" class="local-err-list">
                <div class="muted-text">No runtime errors captured in this session.</div>
            </div>
        </details>
    </div>

    <div class="dock-wrap">
        <nav class="dock" aria-label="Primary actions">
            <button class="btn" type="button" id="dock-layout-btn">Toggle 9P / 12P</button>
            <button class="btn" type="button" id="dock-consensus-btn">Swarm Consensus</button>
            <button class="btn btn-primary" type="button" id="dock-approve-btn">Approve Agent</button>
        </nav>
    </div>

    <dialog id="redirect-dialog" class="modal" aria-modal="true" aria-labelledby="redirect-dialog-title">
        <h3 id="redirect-dialog-title">Redirect Dot</h3>
        <p>Send a new mid-task instruction. The Dot logs this redirect in its signed flight recorder.</p>
        <input id="redirect-dialog-input" class="input modal-input" type="text" placeholder="e.g. Focus on security checks first">
        <div id="redirect-dialog-error" class="field-error" role="alert"></div>
        <div class="modal-actions">
            <button class="btn btn-sm" id="redirect-cancel-btn" type="button">Cancel</button>
            <button class="btn btn-primary btn-sm" id="redirect-confirm-btn" type="button">Send Redirect</button>
        </div>
    </dialog>

    <div id="toast-region" class="toast-region" role="status" aria-live="polite"></div>

    <script>
        let currentLayout = "twelve_panel";
        let lastSnapshot = null;
        let panelFilter = "all";
        let redirectTargetId = "";
        let lastFocusBeforeRedirect = null;
        const sparkData = [1.0, 1.0, 1.0, 1.0, 1.0];
        const latencySamples = [];
        const localErrorRing = [];
        const inFlightMap = new Map();

        function debounce(fn, waitMs = 180) {
            let timer = null;
            return (...args) => {
                clearTimeout(timer);
                timer = setTimeout(() => fn(...args), waitMs);
            };
        }

        function deduped(key, fn) {
            if (inFlightMap.has(key)) return inFlightMap.get(key);
            const p = Promise.resolve().then(fn).finally(() => inFlightMap.delete(key));
            inFlightMap.set(key, p);
            return p;
        }

        function recordLatencyMs(ms) {
            if (!Number.isFinite(ms) || ms < 0) return;
            latencySamples.push(ms);
            if (latencySamples.length > 100) latencySamples.shift();
            const pill = document.getElementById("cockpit-p95-pill");
            if (!pill || !latencySamples.length) return;
            const sorted = latencySamples.slice().sort((a, b) => a - b);
            const idx = Math.min(sorted.length - 1, Math.floor(sorted.length * 0.95));
            pill.textContent = "p95 " + Math.round(sorted[idx]) + "ms";
        }

        async function fetchWithBackoff(url, opts = {}, retries = 2) {
            const delays = [300, 600, 1200];
            let lastErr = null;
            for (let attempt = 0; attempt <= retries; attempt++) {
                const t0 = performance.now();
                try {
                    const res = await fetch(url, opts);
                    recordLatencyMs(performance.now() - t0);
                    if (res.status >= 500 && attempt < retries) {
                        await new Promise(r => setTimeout(r, delays[attempt] || 1200));
                        continue;
                    }
                    return res;
                } catch (err) {
                    recordLatencyMs(performance.now() - t0);
                    lastErr = err;
                    if (attempt >= retries) throw err;
                    await new Promise(r => setTimeout(r, delays[attempt] || 1200));
                }
            }
            throw lastErr || new Error("Network request failed");
        }

        function renderLocalErrors() {
            const countEl = document.getElementById("local-error-count");
            const listEl = document.getElementById("local-error-list");
            if (countEl) countEl.textContent = String(localErrorRing.length);
            if (!listEl) return;
            listEl.innerHTML = "";
            if (!localErrorRing.length) {
                const empty = document.createElement("div");
                empty.className = "muted-text";
                empty.textContent = "No runtime errors captured in this session.";
                listEl.appendChild(empty);
                return;
            }
            localErrorRing.forEach(entry => {
                const item = document.createElement("div");
                item.className = "local-err-item";
                const strong = document.createElement("strong");
                strong.textContent = "[" + entry.time + "] " + entry.source;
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
                second: "2-digit"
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
                msg.textContent = label + " failed to render: " + (err && err.message ? err.message : err);
                card.appendChild(msg);
                if (typeof retryFn === "function") {
                    const btn = document.createElement("button");
                    btn.type = "button";
                    btn.className = "btn btn-xs";
                    btn.textContent = "Retry";
                    btn.addEventListener("click", retryFn);
                    card.appendChild(btn);
                }
                containerEl.appendChild(card);
            }
        }

        function showToast(message, opts) {
            const region = document.getElementById("toast-region");
            if (!region) return;
            const cfg = typeof opts === "boolean" ? { isError: opts } : (opts || {});
            const el = document.createElement("div");
            el.className = "toast" + (cfg.isError ? " error" : "");
            const txt = document.createElement("span");
            txt.textContent = message;
            el.appendChild(txt);
            let done = false;
            const close = () => {
                if (done) return;
                done = true;
                el.remove();
            };
            if (cfg.actionLabel && typeof cfg.onAction === "function") {
                const act = document.createElement("button");
                act.type = "button";
                act.className = "toast-action";
                act.textContent = cfg.actionLabel;
                act.addEventListener("click", () => {
                    close();
                    cfg.onAction();
                });
                el.appendChild(act);
            }
            region.appendChild(el);
            setTimeout(close, cfg.actionLabel ? 5000 : 2800);
        }

        function applyTheme(theme) {
            const next = theme === "light" ? "light" : "dark";
            if (next === "light") document.documentElement.setAttribute("data-theme", "light");
            else document.documentElement.removeAttribute("data-theme");
            try { localStorage.setItem("pandora-cockpit-theme", next); } catch (_) {}
            const btn = document.getElementById("theme-toggle-btn");
            if (btn) btn.textContent = next === "light" ? "Dark" : "Light";
            const meta = document.querySelector('meta[name="theme-color"]');
            if (meta) meta.setAttribute("content", next === "light" ? "#f5f5f4" : "#0b0c10");
            drawSparkline();
        }
        try {
            applyTheme(localStorage.getItem("pandora-cockpit-theme") || "dark");
        } catch (_) {
            applyTheme("dark");
        }
        document.getElementById("theme-toggle-btn")?.addEventListener("click", () => {
            const isLight = document.documentElement.getAttribute("data-theme") === "light";
            applyTheme(isLight ? "dark" : "light");
        });

        function syncLinkState(label, toneClass) {
            const pill = document.getElementById("digest-pill");
            if (pill) {
                pill.textContent = label;
                pill.className = "pill" + (toneClass ? " " + toneClass : "");
            }
            const kpiLink = document.getElementById("kpi-link");
            if (kpiLink) kpiLink.textContent = label;
        }

        function syncLayoutButtons() {
            const s9 = document.getElementById("seg-9p");
            const s12 = document.getElementById("seg-12p");
            if (s9) s9.classList.toggle("active", currentLayout === "nine_panel");
            if (s12) s12.classList.toggle("active", currentLayout !== "nine_panel");
            const matrix = document.getElementById("matrix");
            if (matrix) matrix.className = currentLayout === "nine_panel" ? "grid-9" : "grid-12";
        }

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
                gain.gain.setValueAtTime(0.03, sharedAudioCtx.currentTime);
                gain.gain.exponentialRampToValueAtTime(0.001, sharedAudioCtx.currentTime + 0.14);
                osc.start();
                osc.stop(sharedAudioCtx.currentTime + 0.14);
            } catch (_) {}
        }

        function drawSparkline() {
            const canvas = document.getElementById("sparkline");
            if (!canvas) return;
            const dpr = Math.max(1, Math.min(3, window.devicePixelRatio || 1));
            const cssW = Math.max(240, canvas.clientWidth || 720);
            const cssH = 56;
            if (canvas.width !== Math.round(cssW * dpr) || canvas.height !== Math.round(cssH * dpr)) {
                canvas.width = Math.round(cssW * dpr);
                canvas.height = Math.round(cssH * dpr);
            }
            const ctx = canvas.getContext("2d");
            if (!ctx) return;
            ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
            ctx.clearRect(0, 0, cssW, cssH);

            const isLight = document.documentElement.getAttribute("data-theme") === "light";
            const lineColor = isLight ? "#2563eb" : "#3b82f6";
            const fillTop = isLight ? "rgba(37, 99, 235, 0.20)" : "rgba(59, 130, 246, 0.24)";
            const fillBottom = isLight ? "rgba(37, 99, 235, 0.01)" : "rgba(59, 130, 246, 0.01)";
            const padY = 8;
            const step = cssW / Math.max(sparkData.length - 1, 1);
            const pts = sparkData.map((val, i) => ({
                x: i * step,
                y: cssH - (Math.max(0, Math.min(1, val)) * (cssH - padY * 2)) - padY
            }));

            ctx.beginPath();
            ctx.moveTo(pts[0].x, pts[0].y);
            for (let i = 0; i < pts.length - 1; i++) {
                const midX = (pts[i].x + pts[i + 1].x) / 2;
                const midY = (pts[i].y + pts[i + 1].y) / 2;
                ctx.quadraticCurveTo(pts[i].x, pts[i].y, midX, midY);
            }
            const last = pts[pts.length - 1];
            ctx.lineTo(last.x, last.y);
            ctx.strokeStyle = lineColor;
            ctx.lineWidth = 2;
            ctx.stroke();

            ctx.lineTo(cssW, cssH);
            ctx.lineTo(0, cssH);
            ctx.closePath();
            const grad = ctx.createLinearGradient(0, 0, 0, cssH);
            grad.addColorStop(0, fillTop);
            grad.addColorStop(1, fillBottom);
            ctx.fillStyle = grad;
            ctx.fill();
        }

        function updateSparkline(ratio) {
            sparkData.push(ratio);
            if (sparkData.length > 30) sparkData.shift();
            drawSparkline();
            const pct = Math.round(ratio * 100);
            const rateEl = document.getElementById("sparkline-rate");
            if (rateEl) rateEl.textContent = pct + "% NOMINAL";
        }
        window.addEventListener("resize", debounce(drawSparkline, 120));

        function escapeHtml(val) {
            return String(val ?? "")
                .replace(/&/g, "&amp;")
                .replace(/</g, "&lt;")
                .replace(/>/g, "&gt;")
                .replace(/"/g, "&quot;")
                .replace(/'/g, "&#39;");
        }

        function renderPanelsOnly() {
            const matrix = document.getElementById("matrix");
            if (!matrix) return;
            syncLayoutButtons();
            withRenderBoundary(matrix, "Telemetry Matrix", () => {
                const panels = lastSnapshot && Array.isArray(lastSnapshot.panels) ? lastSnapshot.panels : [];
                const q = (document.getElementById("panel-search-input")?.value || "").trim().toLowerCase();
                const filtered = panels.filter(p => {
                    const h = String(p.health || "healthy").toLowerCase();
                    if (panelFilter === "healthy" && h !== "healthy") return false;
                    if (panelFilter === "attention" && h === "healthy") return false;
                    if (!q) return true;
                    return String(p.title || "").toLowerCase().includes(q)
                        || String(p.kind || "").toLowerCase().includes(q)
                        || String(p.headline || "").toLowerCase().includes(q);
                });
                if (!filtered.length) {
                    matrix.innerHTML = `<div class="empty-state">${panels.length ? "No telemetry panels match the current filter." : "Waiting for telemetry snapshot…"}</div>`;
                    return;
                }
                matrix.innerHTML = filtered.map(p => {
                    const isHealthy = String(p.health || "healthy").toLowerCase() === "healthy";
                    const metricsHtml = p.metrics && typeof p.metrics === "object"
                        ? Object.entries(p.metrics).map(([k, v]) => `
                            <div class="metric-row"><span>${escapeHtml(k)}</span><span>${escapeHtml(v)}</span></div>
                        `).join("")
                        : "";
                    return `
                    <div class="panel-card">
                        <div class="panel-title"><span>${escapeHtml(p.title)}</span><span class="panel-health-tag${isHealthy ? "" : " warn"}">${escapeHtml((p.health || "healthy").toUpperCase())}</span></div>
                        <div class="panel-headline">${escapeHtml(p.headline || "")}</div>
                        <div class="panel-metrics">${metricsHtml}</div>
                    </div>
                    `;
                }).join("");
            }, renderPanelsOnly);
        }

        function renderSnapshot(snap) {
            if (!snap) return;
            lastSnapshot = snap;
            currentLayout = snap.layout || currentLayout;
            const healthy = snap.healthy_panels ?? snap.panel_count ?? 12;
            const total = snap.panel_count || 12;
            const healthPill = document.getElementById("health-pill");
            if (healthPill) {
                healthPill.textContent = healthy + "/" + total + " HEALTHY";
                healthPill.className = "pill " + (healthy >= total ? "ok" : "warn");
            }
            const kpiH = document.getElementById("kpi-healthy");
            const kpiT = document.getElementById("kpi-total");
            if (kpiH) kpiH.textContent = String(healthy);
            if (kpiT) kpiT.textContent = String(total);
            updateSparkline(healthy / Math.max(total, 1));
            renderPanelsOnly();
        }

        async function setLayout(next) {
            triggerHaptic("tap");
            currentLayout = next;
            syncLayoutButtons();
            if (ws && ws.readyState === WebSocket.OPEN) {
                ws.send(JSON.stringify({action: "layout", layout: next}));
            } else {
                const res = await fetchWithBackoff("/api/action/layout", {
                    method: "POST",
                    headers: {"Content-Type": "application/json"},
                    body: JSON.stringify({layout: next})
                });
                if (res.ok) { const d = await res.json(); currentLayout = d.layout; syncLayoutButtons(); }
            }
        }

        async function toggleLayout() {
            const next = currentLayout === "nine_panel" ? "twelve_panel" : "nine_panel";
            await setLayout(next);
        }

        async function runConsensus() {
            triggerHaptic("consensus");
            if (ws && ws.readyState === WebSocket.OPEN) {
                ws.send(JSON.stringify({action: "consensus", threshold: 0.50, divergence: 0.45}));
            } else {
                await fetchWithBackoff("/api/action/consensus", {
                    method: "POST",
                    headers: {"Content-Type": "application/json"},
                    body: JSON.stringify({threshold: 0.50, divergence: 0.45})
                });
            }
            showToast("Swarm consensus triggered");
        }

        async function approvePending() {
            triggerHaptic("tap");
            let targetId = "appr-live";
            try {
                const listRes = await fetchWithBackoff("/api/approvals?status=pending");
                if (listRes.ok) {
                    const data = await listRes.json();
                    if (Array.isArray(data.approvals) && data.approvals.length > 0) {
                        targetId = data.approvals[0].id;
                    }
                }
            } catch (_) {}
            await fetchWithBackoff("/api/action/approve", {
                method: "POST",
                headers: {"Content-Type": "application/json"},
                body: JSON.stringify({approval_id: targetId, allow: true, approver_id: "mobile-operator"})
            });
            showToast("Approval sent for " + targetId);
        }

        document.getElementById("dock-layout-btn")?.addEventListener("click", toggleLayout);
        document.getElementById("dock-consensus-btn")?.addEventListener("click", runConsensus);
        document.getElementById("dock-approve-btn")?.addEventListener("click", approvePending);
        document.getElementById("seg-9p")?.addEventListener("click", () => setLayout("nine_panel"));
        document.getElementById("seg-12p")?.addEventListener("click", () => setLayout("twelve_panel"));

        document.getElementById("panel-search-input")?.addEventListener("input", debounce(renderPanelsOnly, 180));
        document.querySelectorAll("[data-panel-filter]").forEach(btn => {
            btn.addEventListener("click", () => {
                panelFilter = btn.dataset.panelFilter || "all";
                document.querySelectorAll("[data-panel-filter]").forEach(b => b.classList.toggle("active", b === btn));
                renderPanelsOnly();
            });
        });

        // Swipe gestures (skip when interacting with form controls or dialogs)
        let touchStartX = 0;
        let touchStartY = 0;
        let touchIgnored = false;
        document.addEventListener("touchstart", e => {
            const tag = e.target && e.target.closest ? e.target.closest("input, textarea, dialog, button, select") : null;
            touchIgnored = Boolean(tag);
            touchStartX = e.changedTouches[0].screenX;
            touchStartY = e.changedTouches[0].screenY;
        }, {passive: true});
        document.addEventListener("touchend", e => {
            if (touchIgnored) return;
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
                    syncLinkState("WS SYNCING...", "accent");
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
                            if (msg.status === "up_to_date") {
                                syncLinkState("WS LIVE (IN SYNC)", "accent");
                            } else if (msg.status === "catch_up") {
                                syncLinkState("WS LIVE (+" + (msg.missed_packets_count || (msg.records ? msg.records.length : 0)) + " SYNCED)", "ok");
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
                                syncLinkState("WS LIVE (RE-BASELINED)", "warn");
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
                    syncLinkState("SSE FALLBACK", "warn");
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

        function setFieldErr(inputId, errId, msg) {
            const input = document.getElementById(inputId);
            const err = document.getElementById(errId);
            if (input) input.classList.add("input-invalid");
            if (err) err.textContent = msg;
        }
        function clearFieldErr(inputId, errId) {
            const input = document.getElementById(inputId);
            const err = document.getElementById(errId);
            if (input) input.classList.remove("input-invalid");
            if (err) err.textContent = "";
        }

        function setDotsFeedback(msg, tone) {
            const el = document.getElementById("dots-feedback");
            if (!el) return;
            el.textContent = msg;
            el.className = "feedback-line " + (tone === true || tone === "err" ? "err" : tone === "warn" ? "warn" : "ok");
        }

        async function refreshReliabilityAndDefense() {
            return deduped("reliability-defense", async () => {
                try {
                    const [relRes, sanRes, panRes, gorRes, pinRes, busRes] = await Promise.all([
                        fetchWithBackoff("/api/reliability"),
                        fetchWithBackoff("/api/sanjay/status"),
                        fetchWithBackoff("/api/panoptikon/status"),
                        fetchWithBackoff("/api/panoptikon/gorgon"),
                        fetchWithBackoff("/api/panoptikon/pins"),
                        fetchWithBackoff("/api/sanjay/bus")
                    ]);
                    if (pinRes.ok) {
                        const pin = await pinRes.json();
                        const el = document.getElementById("panoptikon-pins-val");
                        const drifts = Array.isArray(pin.drifts) ? pin.drifts.length : 0;
                        if (el) el.textContent = (pin.count || 0) + " pinned (" + drifts + " drifts)";
                    }
                    if (busRes.ok) {
                        const bus = await busRes.json();
                        const el = document.getElementById("sanjay-bus-val");
                        if (el) el.textContent = (bus.online ? "ONLINE" : "OFFLINE") + " • epoch " + (bus.active_epoch || 1);
                    }
                    if (gorRes.ok) {
                        const gor = await gorRes.json();
                        const el = document.getElementById("gorgon-trend-val");
                        const tr = gor.trend || {};
                        if (el) el.textContent = (tr.sample_count || 0) + " scans • avg " + (tr.avg_score || 0);
                    }
                    if (relRes.ok) {
                        const rel = await relRes.json();
                        const pill = document.getElementById("reliability-pill");
                        if (pill) {
                            const sec = Number(rel.security_adjusted_reliability_at_1 ?? 1).toFixed(2);
                            pill.textContent = "sec@1 " + sec;
                            pill.className = "pill ok";
                        }
                    }
                    if (sanRes.ok) {
                        const san = await sanRes.json();
                        const el = document.getElementById("sanjay-count-val");
                        if (el) el.textContent = (san.total_modules || 28) + " / 28 ACTIVE";
                    }
                    if (panRes.ok) {
                        const pan = await panRes.json();
                        const el = document.getElementById("panoptikon-count-val");
                        if (el) el.textContent = (pan.total_modules || 31) + " / 31 ACTIVE";
                    }
                } catch (_) {
                    const pill = document.getElementById("reliability-pill");
                    if (pill) pill.textContent = "OFFLINE";
                }
            });
        }
        document.getElementById("reliability-refresh-btn")?.addEventListener("click", refreshReliabilityAndDefense);
        document.getElementById("babel-normalize-btn")?.addEventListener("click", async () => {
            const input = document.getElementById("babel-text-input");
            const out = document.getElementById("babel-output");
            const text = (input?.value || "").trim();
            if (!out) return;
            if (!text) {
                out.textContent = "Enter text to normalize.";
                out.className = "feedback-line warn";
                return;
            }
            try {
                const res = await fetchWithBackoff("/api/sanjay/babel", {
                    method: "POST",
                    headers: { "Content-Type": "application/json" },
                    body: JSON.stringify({ text })
                });
                const data = await res.json().catch(() => ({}));
                if (res.ok) {
                    const tokens = Array.isArray(data.normalized_tokens) ? data.normalized_tokens.join(", ") : "";
                    out.textContent = (data.detected_script_or_dialect || "unknown") + " -> [" + tokens + "]";
                    out.className = "feedback-line ok";
                } else {
                    out.textContent = "Error: " + (data.error || res.status);
                    out.className = "feedback-line err";
                }
            } catch (err) {
                out.textContent = "Normalize failed: " + err;
                out.className = "feedback-line err";
            }
        });
        document.getElementById("pafm-probe-btn")?.addEventListener("click", async () => {
            const out = document.getElementById("pafm-settling-output");
            const count = Number(document.getElementById("pafm-impaired-input")?.value || 0);
            if (!out) return;
            try {
                const res = await fetchWithBackoff("/api/sanjay/pafm?impaired=" + encodeURIComponent(String(count)));
                const data = await res.json().catch(() => ({}));
                if (res.ok) {
                    const q = Array.isArray(data.recovery_queue) ? data.recovery_queue.slice(0, 4).join(" -> ") : "";
                    out.textContent = "PAFM " + (data.active ? "ACTIVE (T3 SUSPENDED)" : "STANDBY") + " | impaired=" + data.impaired_count + "/" + data.total_modules + (q ? " | next: " + q : "");
                    out.className = "feedback-line " + (data.active ? "warn" : "ok");
                }
            } catch (err) {
                out.textContent = "PAFM probe failed: " + err;
                out.className = "feedback-line err";
            }
        });
        document.getElementById("settling-probe-btn")?.addEventListener("click", async () => {
            const out = document.getElementById("pafm-settling-output");
            if (!out) return;
            try {
                const res = await fetchWithBackoff("/api/sanjay/settling", {
                    method: "POST",
                    headers: { "Content-Type": "application/json" },
                    body: JSON.stringify({ window: 4, hashes: ["h1", "h2", "h1", "h2"] })
                });
                const data = await res.json().catch(() => ({}));
                if (res.ok) {
                    out.textContent = "SettlingDetector(w=" + data.window + "): settled=" + data.settled + " at step " + data.settled_at_step;
                    out.className = "feedback-line " + (data.settled ? "warn" : "ok");
                }
            } catch (err) {
                out.textContent = "Settling probe failed: " + err;
                out.className = "feedback-line err";
            }
        });
        refreshReliabilityAndDefense();

        async function refreshDotsAndPlugins() {
            return deduped("cockpit-ops", async () => {
                try {
                    const [dotsRes, plugRes, brRes] = await Promise.all([
                        fetchWithBackoff("/api/dots"),
                        fetchWithBackoff("/api/plugins/verticals"),
                        fetchWithBackoff("/api/browser/status")
                    ]);
                    if (dotsRes.ok) {
                        const data = await dotsRes.json();
                        const dots = Array.isArray(data.dots) ? data.dots : [];
                        document.getElementById("dots-count").textContent = dots.length + " DOTS";
                        const kpiDots = document.getElementById("kpi-dots");
                        if (kpiDots) kpiDots.textContent = String(dots.length);
                        const el = document.getElementById("dots-list");
                        withRenderBoundary(el, "Always-On Dots", () => {
                            if (dots.length === 0) {
                                el.innerHTML = `<div class="metric-row"><span>No active Dots yet</span><span>pandora dot spawn</span></div>`;
                                return;
                            }
                            el.innerHTML = "";
                            dots.forEach(d => {
                                const hasTakeover = Boolean(d.pending_takeover);
                                const row = document.createElement("div");
                                row.className = "dot-row" + (hasTakeover ? " takeover" : "");
                                const head = document.createElement("div");
                                head.className = "metric-row";
                                const nm = document.createElement("strong");
                                nm.textContent = (d.name || d.dot_id) + " (" + d.dot_id + ")";
                                const st = document.createElement("span");
                                st.textContent = String(d.state || "").toUpperCase() + (hasTakeover ? " [TAKEOVER]" : "");
                                head.appendChild(nm);
                                head.appendChild(st);
                                const gl = document.createElement("div");
                                gl.className = "metric-row";
                                const gTxt = document.createElement("span");
                                gTxt.textContent = d.goal || "";
                                const gSteps = document.createElement("span");
                                gSteps.textContent = ((d.flight_log || []).length) + " steps";
                                gl.appendChild(gTxt);
                                gl.appendChild(gSteps);
                                const acts = document.createElement("div");
                                acts.className = "dot-actions";
                                const mk = (label, fn) => {
                                    const b = document.createElement("button");
                                    b.type = "button";
                                    b.className = "btn btn-xs";
                                    b.textContent = label;
                                    b.addEventListener("click", fn);
                                    return b;
                                };
                                acts.appendChild(mk("Pause", () => dotPause(d.dot_id)));
                                acts.appendChild(mk("Resume", () => dotResume(d.dot_id)));
                                acts.appendChild(mk("Redirect", () => openRedirectDialog(d.dot_id)));
                                acts.appendChild(mk("Approve", () => dotApprove(d.dot_id)));
                                acts.appendChild(mk("Verify Log", () => dotVerify(d.dot_id)));
                                row.appendChild(head);
                                row.appendChild(gl);
                                row.appendChild(acts);
                                el.appendChild(row);
                            });
                        }, refreshDotsAndPlugins);
                    }
                    if (plugRes.ok) {
                        const pdata = await plugRes.json();
                        const packs = Array.isArray(pdata.packs) ? pdata.packs : [];
                        const enabledCount = packs.filter(p => p.enabled).length;
                        const countEl = document.getElementById("plugins-count");
                        if (countEl) countEl.textContent = enabledCount + "/" + packs.length + " ON";
                        const listEl = document.getElementById("plugins-list");
                        withRenderBoundary(listEl, "Vertical Plugins", () => {
                            listEl.innerHTML = "";
                            packs.forEach(p => {
                                const row = document.createElement("div");
                                row.className = "metric-row plugin-row";
                                const label = document.createElement("span");
                                label.textContent = p.display_name || p.pack_id;
                                const btn = document.createElement("button");
                                btn.type = "button";
                                let curr = Boolean(p.enabled);
                                const syncBtn = val => {
                                    btn.className = "plugin-chip" + (val ? " enabled" : "");
                                    btn.textContent = val ? "ENABLED" : "OFF";
                                };
                                syncBtn(curr);
                                btn.addEventListener("click", async () => {
                                    const prev = curr;
                                    const next = !prev;
                                    curr = next;
                                    syncBtn(next);
                                    const ok = await pluginToggle(p.pack_id, next);
                                    if (!ok) {
                                        curr = prev;
                                        syncBtn(prev);
                                    } else {
                                        showToast((p.display_name || p.pack_id) + (next ? " enabled" : " disabled"), {
                                            actionLabel: "Undo",
                                            onAction: () => pluginToggle(p.pack_id, prev)
                                        });
                                    }
                                });
                                row.appendChild(label);
                                row.appendChild(btn);
                                listEl.appendChild(row);
                            });
                        }, refreshDotsAndPlugins);
                    }
                    if (brRes.ok) {
                        const bdata = await brRes.json();
                        const bin = bdata.gecko_binary ? "GECKO READY" : "SOCKS5 :" + (bdata.tor_socks_port || 9050);
                        document.getElementById("browser-pill").textContent = bin;
                    }
                } catch (_) {}
            });
        }

        async function dotSpawn() {
            const nameEl = document.getElementById("dot-name-input");
            const goalEl = document.getElementById("dot-goal-input");
            const name = (nameEl?.value || "").trim();
            const goal = (goalEl?.value || "").trim();
            if (name.length < 2) {
                setFieldErr("dot-name-input", "dot-form-error", "Dot name must be at least 2 characters.");
                nameEl?.focus();
                return;
            }
            if (goal.length < 3) {
                setFieldErr("dot-goal-input", "dot-form-error", "Dot goal must be at least 3 characters.");
                goalEl?.focus();
                return;
            }
            clearFieldErr("dot-name-input", "dot-form-error");
            clearFieldErr("dot-goal-input", "dot-form-error");
            triggerHaptic("tap");
            const res = await fetchWithBackoff("/api/dots/spawn", {
                method: "POST",
                headers: {"Content-Type": "application/json"},
                body: JSON.stringify({name, goal})
            });
            const data = await res.json().catch(() => ({}));
            if (res.ok) {
                nameEl.value = "";
                goalEl.value = "";
                setDotsFeedback("Spawned " + (data.dot?.dot_id || name), "ok");
                showToast("Spawned " + (data.dot?.dot_id || name));
            } else {
                setFieldErr("dot-name-input", "dot-form-error", data.error || ("HTTP " + res.status));
                setDotsFeedback("Spawn failed: " + (data.error || res.status), "err");
            }
            refreshDotsAndPlugins();
        }

        async function dotPause(dotId) {
            triggerHaptic("tap");
            const res = await fetchWithBackoff("/api/dots/pause", {
                method: "POST",
                headers: {"Content-Type": "application/json"},
                body: JSON.stringify({dot_id: dotId, reason: "cockpit-web pause"})
            });
            if (res.ok) {
                setDotsFeedback("Paused " + dotId, "ok");
                showToast("Paused " + dotId, { actionLabel: "Undo", onAction: () => dotResume(dotId) });
            } else {
                setDotsFeedback("Pause failed for " + dotId, "err");
            }
            refreshDotsAndPlugins();
        }

        async function dotResume(dotId) {
            triggerHaptic("tap");
            const res = await fetchWithBackoff("/api/dots/resume", {
                method: "POST",
                headers: {"Content-Type": "application/json"},
                body: JSON.stringify({dot_id: dotId})
            });
            if (res.ok) {
                setDotsFeedback("Resumed " + dotId, "ok");
                showToast("Resumed " + dotId, { actionLabel: "Undo", onAction: () => dotPause(dotId) });
            } else {
                setDotsFeedback("Resume failed for " + dotId, "err");
            }
            refreshDotsAndPlugins();
        }

        const redirectDialog = document.getElementById("redirect-dialog");
        const redirectInput = document.getElementById("redirect-dialog-input");
        const redirectTitle = document.getElementById("redirect-dialog-title");
        function openRedirectDialog(dotId) {
            if (!redirectDialog) return;
            redirectTargetId = dotId;
            lastFocusBeforeRedirect = document.activeElement;
            if (redirectTitle) redirectTitle.textContent = "Redirect " + dotId;
            if (redirectInput) redirectInput.value = "";
            clearFieldErr("redirect-dialog-input", "redirect-dialog-error");
            redirectDialog.showModal();
            redirectInput?.focus();
        }
        redirectDialog?.addEventListener("close", () => {
            if (lastFocusBeforeRedirect && lastFocusBeforeRedirect.focus) lastFocusBeforeRedirect.focus();
            lastFocusBeforeRedirect = null;
        });
        document.getElementById("redirect-cancel-btn")?.addEventListener("click", () => redirectDialog?.close());
        document.getElementById("redirect-confirm-btn")?.addEventListener("click", async () => {
            const instruction = (redirectInput?.value || "").trim();
            if (instruction.length < 3) {
                setFieldErr("redirect-dialog-input", "redirect-dialog-error", "Instruction must be at least 3 characters.");
                redirectInput?.focus();
                return;
            }
            const dotId = redirectTargetId;
            redirectDialog?.close();
            if (!dotId) return;
            triggerHaptic("tap");
            await fetchWithBackoff("/api/dots/redirect", {
                method: "POST",
                headers: {"Content-Type": "application/json"},
                body: JSON.stringify({dot_id: dotId, instruction})
            });
            showToast("Redirected " + dotId);
            refreshDotsAndPlugins();
        });
        redirectInput?.addEventListener("keydown", e => {
            if (e.key === "Enter") {
                e.preventDefault();
                document.getElementById("redirect-confirm-btn")?.click();
            }
        });

        async function dotApprove(dotId) {
            triggerHaptic("consensus");
            await fetchWithBackoff("/api/dots/approve", {
                method: "POST",
                headers: {"Content-Type": "application/json"},
                body: JSON.stringify({dot_id: dotId})
            });
            showToast("Approved " + dotId);
            refreshDotsAndPlugins();
        }

        async function dotVerify(dotId) {
            triggerHaptic("tap");
            const res = await fetchWithBackoff("/api/dots/verify", {
                method: "POST",
                headers: {"Content-Type": "application/json"},
                body: JSON.stringify({dot_id: dotId})
            });
            const data = await res.json().catch(() => ({}));
            if (res.ok) {
                setDotsFeedback(
                    dotId + " flight log: " + (data.valid ? "VERIFIED" : "TAMPERED") + " (" + (data.steps || 0) + " steps)",
                    data.valid ? "ok" : "err"
                );
            } else {
                setDotsFeedback("Verify failed: " + (data.error || res.status), "err");
            }
        }

        async function pluginToggle(packId, enabled) {
            triggerHaptic("tap");
            try {
                const res = await fetchWithBackoff("/api/plugins/verticals/toggle", {
                    method: "POST",
                    headers: {"Content-Type": "application/json"},
                    body: JSON.stringify({pack_id: packId, enabled})
                });
                refreshDotsAndPlugins();
                return res.ok;
            } catch (_) {
                showToast("Plugin toggle failed", true);
                return false;
            }
        }

        async function browserCheckUrl() {
            const urlInput = document.getElementById("browser-url-input");
            const outEl = document.getElementById("browser-result");
            const rawUrl = (urlInput?.value || "").trim();
            if (!rawUrl || !/^https?:\/\//i.test(rawUrl)) {
                setFieldErr("browser-url-input", "browser-url-error", "Enter a valid http:// or https:// URL.");
                urlInput?.focus();
                return;
            }
            clearFieldErr("browser-url-input", "browser-url-error");
            if (!outEl) return;
            triggerHaptic("tap");
            const res = await fetchWithBackoff("/api/browser/check-url", {
                method: "POST",
                headers: {"Content-Type": "application/json"},
                body: JSON.stringify({url: rawUrl})
            });
            const data = await res.json().catch(() => ({}));
            if (data.allowed && data.target) {
                const mode = data.target.is_onion_v3 ? "TOR .ONION v3 (HITL REQUIRED)" : "CLEARNET OK";
                outEl.textContent = mode + " → " + data.target.canonical_url;
                outEl.className = "feedback-line " + (data.target.is_onion_v3 ? "warn" : "ok");
            } else {
                outEl.textContent = "BLOCKED: " + (data.error || "invalid url");
                outEl.className = "feedback-line err";
            }
        }

        async function sanitizeHtmlPayload() {
            const html = document.getElementById("sanitize-html-input")?.value || "";
            const out = document.getElementById("sanitize-html-output");
            if (!out) return;
            try {
                const res = await fetchWithBackoff("/api/browser/sanitize", {
                    method: "POST",
                    headers: {"Content-Type": "application/json"},
                    body: JSON.stringify({html})
                });
                const data = await res.json().catch(() => ({}));
                out.textContent = JSON.stringify(data.sanitized ?? data, null, 2);
            } catch (err) {
                out.textContent = "Sanitize failed: " + err;
            }
        }

        document.getElementById("dot-spawn-btn")?.addEventListener("click", dotSpawn);
        document.getElementById("dot-name-input")?.addEventListener("input", () => clearFieldErr("dot-name-input", "dot-form-error"));
        document.getElementById("dot-goal-input")?.addEventListener("input", () => clearFieldErr("dot-goal-input", "dot-form-error"));
        document.getElementById("browser-check-btn")?.addEventListener("click", browserCheckUrl);
        document.getElementById("browser-url-input")?.addEventListener("input", () => clearFieldErr("browser-url-input", "browser-url-error"));
        document.getElementById("sanitize-html-btn")?.addEventListener("click", sanitizeHtmlPayload);

        // Local error ring buffer & offline banner
        window.addEventListener("error", ev => recordLocalError("window", ev.error || ev.message || "Unhandled error"));
        window.addEventListener("unhandledrejection", ev => recordLocalError("promise", ev.reason || "Unhandled rejection"));
        document.getElementById("clear-errors-btn")?.addEventListener("click", () => {
            localErrorRing.length = 0;
            renderLocalErrors();
        });
        function syncOfflineBanner() {
            const banner = document.getElementById("offline-banner");
            if (banner) banner.hidden = navigator.onLine !== false;
        }
        window.addEventListener("online", syncOfflineBanner);
        window.addEventListener("offline", syncOfflineBanner);
        syncOfflineBanner();

        drawSparkline();
        fetchWithBackoff("/api/snapshot").then(r => r.json()).then(renderSnapshot).catch(() => {
            renderPanelsOnly();
        });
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
                },
                {
                    name: "pandora_get_reliability",
                    description: "Fetch arXiv:2603.29231v1 Reliability Science baseline, MOP thresholds, and sec@1 score",
                    inputSchema: { type: "object", properties: {} },
                    execute: async () => (await fetch("/api/reliability")).json()
                },
                {
                    name: "pandora_get_sanjay_status",
                    description: "Fetch 28-module SANJAY defensive layer catalog and active layer breakdown",
                    inputSchema: { type: "object", properties: {} },
                    execute: async () => (await fetch("/api/sanjay/status")).json()
                },
                {
                    name: "pandora_get_panoptikon_status",
                    description: "Fetch 31-module PANOPTIKON defense & quality suite breakdown",
                    inputSchema: { type: "object", properties: {} },
                    execute: async () => (await fetch("/api/panoptikon/status")).json()
                },
                {
                    name: "pandora_babel_normalize",
                    description: "Normalize Indic, Banglish, Hinglish, and 45+ language commands into canonical intents via SANJAY Babel Engine",
                    inputSchema: { type: "object", required: ["text"], properties: { text: { type: "string" } } },
                    execute: async (args) => (await fetch("/api/sanjay/babel", {
                        method: "POST",
                        headers: { "Content-Type": "application/json" },
                        body: JSON.stringify(args || {})
                    })).json()
                },
                {
                    name: "pandora_get_sanjay_pafm",
                    description: "Evaluate SANJAY PARAGON PAFM cascade fallback and deterministic recovery queue",
                    inputSchema: { type: "object", properties: { impaired: { type: "integer" } } },
                    execute: async (args) => (await fetch("/api/sanjay/pafm?impaired=" + encodeURIComponent(String((args && args.impaired) ?? 0)))).json()
                },
                {
                    name: "pandora_sanjay_settling",
                    description: "Detect fixed-point or 2-cycle loop settling across workspace state hashes",
                    inputSchema: { type: "object", required: ["hashes"], properties: { window: { type: "integer" }, hashes: { type: "array", items: { type: "string" } } } },
                    execute: async (args) => (await fetch("/api/sanjay/settling", {
                        method: "POST",
                        headers: { "Content-Type": "application/json" },
                        body: JSON.stringify(args || {})
                    })).json()
                },
                {
                    name: "pandora_sanjay_decontaminate",
                    description: "Strip failed attempt turns via arXiv:2605.08563 Retry Decontamination",
                    inputSchema: { type: "object", required: ["turns"], properties: { turns: { type: "array" } } },
                    execute: async (args) => (await fetch("/api/sanjay/decontaminate", {
                        method: "POST",
                        headers: { "Content-Type": "application/json" },
                        body: JSON.stringify(args || {})
                    })).json()
                },
                {
                    name: "pandora_moloch_preflight",
                    description: "Run PANOPTIKON #31 MOLOCH irreversible-action pre-flight gate",
                    inputSchema: { type: "object", required: ["proposed_action"], properties: { proposed_action: { type: "string" }, operator_confirmed: { type: "boolean" }, checkpoint_ready: { type: "boolean" }, upstream_blocks: { type: "array", items: { type: "string" } } } },
                    execute: async (args) => (await fetch("/api/panoptikon/moloch-check", {
                        method: "POST",
                        headers: { "Content-Type": "application/json" },
                        body: JSON.stringify(args || {})
                    })).json()
                },
                {
                    name: "pandora_get_gorgon_trend",
                    description: "Fetch PANOPTIKON GORGON ARRAY historical scan trend summary and recent metrics",
                    inputSchema: { type: "object", properties: {} },
                    execute: async () => (await fetch("/api/panoptikon/gorgon")).json()
                },
                {
                    name: "pandora_tx_readiness",
                    description: "Check whether a PatchTx transaction has any post-transaction file divergence before rollback",
                    inputSchema: { type: "object", required: ["tx_id"], properties: { tx_id: { type: "string" } } },
                    execute: async (args) => (await fetch("/api/tx/readiness?tx_id=" + encodeURIComponent((args && args.tx_id) || ""))).json()
                },
                {
                    name: "pandora_get_panoptikon_pins",
                    description: "List MNEMOSYNE OVERRIDE pinned invariant files and verify SHA-256 drift",
                    inputSchema: { type: "object", properties: {} },
                    execute: async () => (await fetch("/api/panoptikon/pins")).json()
                },
                {
                    name: "pandora_get_sanjay_governance",
                    description: "Fetch SANJAY Rudra's Wraith governance tiers, PAFM state, and dead-reckoning status",
                    inputSchema: { type: "object", properties: {} },
                    execute: async () => (await fetch("/api/sanjay/governance")).json()
                },
                {
                    name: "pandora_get_sanjay_bus",
                    description: "Fetch SANJAY B.O.P. zero-trust bus connectivity, epoch, and Indra's Net queue status",
                    inputSchema: { type: "object", properties: {} },
                    execute: async () => (await fetch("/api/sanjay/bus")).json()
                },
                {
                    name: "pandora_check_ignore_rule",
                    description: "Test whether a .panoptikonignore rule suppresses a finding code or is blocked by the safety floor",
                    inputSchema: { type: "object", required: ["ignore_rules", "code"], properties: { ignore_rules: { type: "string" }, code: { type: "string" } } },
                    execute: async (args) => (await fetch("/api/panoptikon/ignore-check", {
                        method: "POST",
                        headers: { "Content-Type": "application/json" },
                        body: JSON.stringify(args || {})
                    })).json()
                },
                {
                    name: "pandora_get_sanjay_command",
                    description: "Fetch SANJAY Command Hub plan, order, Apollo write, and CHANAKYA STOP counts",
                    inputSchema: { type: "object", properties: {} },
                    execute: async () => (await fetch("/api/sanjay/command")).json()
                },
                {
                    name: "pandora_get_sanjay_resilience",
                    description: "Fetch SANJAY Anubis Ledger integrity, snapshot count, and Phoenix Core notification telemetry",
                    inputSchema: { type: "object", properties: {} },
                    execute: async () => (await fetch("/api/sanjay/resilience")).json()
                },
                {
                    name: "pandora_get_panoptikon_summary",
                    description: "Fetch baseline PANOPTIKON 31-module score and severity summary",
                    inputSchema: { type: "object", properties: {} },
                    execute: async () => (await fetch("/api/panoptikon/summary")).json()
                },
                {
                    name: "pandora_get_babel_language_count",
                    description: "Fetch count of languages and code-mixed dialects supported by SANJAY Babel Engine",
                    inputSchema: { type: "object", properties: {} },
                    execute: async () => (await fetch("/api/sanjay/babel/supported-count")).json()
                },
                {
                    name: "pandora_get_panoptikon_layers",
                    description: "Fetch canonical 8 PANOPTIKON architectural layer slugs and labels",
                    inputSchema: { type: "object", properties: {} },
                    execute: async () => (await fetch("/api/panoptikon/layers")).json()
                },
                {
                    name: "pandora_get_panoptikon_modules",
                    description: "Fetch all 31 PANOPTIKON module slugs",
                    inputSchema: { type: "object", properties: {} },
                    execute: async () => (await fetch("/api/panoptikon/modules")).json()
                },
                {
                    name: "pandora_get_sanjay_module_count",
                    description: "Fetch total count of consolidated SANJAY defensive modules",
                    inputSchema: { type: "object", properties: {} },
                    execute: async () => (await fetch("/api/sanjay/modules/count")).json()
                },
                {
                    name: "pandora_get_sanjay_sentinel",
                    description: "Fetch SANJAY Sentinel alert, canary, dampening, and fast-lane telemetry",
                    inputSchema: { type: "object", properties: {} },
                    execute: async () => (await fetch("/api/sanjay/sentinel")).json()
                },
                {
                    name: "pandora_get_reliability_thresholds",
                    description: "Fetch calibrated arXiv:2603.29231v1 Reliability Science MOP and circuit-breaker thresholds",
                    inputSchema: { type: "object", properties: {} },
                    execute: async () => (await fetch("/api/reliability/thresholds")).json()
                },
                {
                    name: "pandora_get_sanjay_paragon",
                    description: "Fetch SANJAY PARAGON PAFM state and bounded tool-cache telemetry",
                    inputSchema: { type: "object", properties: {} },
                    execute: async () => (await fetch("/api/sanjay/paragon")).json()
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
  "background_color": "#0b0c10",
  "theme_color": "#3b82f6",
  "categories": ["utilities", "developer", "productivity"],
  "description": "Real-time Autonomous Cockpit, Byzantine Swarm Telemetry, Offline Sync & Mobile Controls",
  "icons": [
    {
      "src": "data:image/svg+xml,<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 192 192'><rect width='192' height='192' rx='38' fill='%230b0c10'/><circle cx='96' cy='96' r='68' fill='none' stroke='%233b82f6' stroke-width='14'/><polygon points='96,44 140,124 52,124' fill='none' stroke='%2310b981' stroke-width='10' stroke-linejoin='round'/><circle cx='96' cy='96' r='14' fill='%233b82f6'/></svg>",
      "sizes": "192x192",
      "type": "image/svg+xml",
      "purpose": "any maskable"
    },
    {
      "src": "data:image/svg+xml,<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 512 512'><rect width='512' height='512' rx='100' fill='%230b0c10'/><circle cx='256' cy='256' r='180' fill='none' stroke='%233b82f6' stroke-width='36'/><polygon points='256,120 376,330 136,330' fill='none' stroke='%2310b981' stroke-width='28' stroke-linejoin='round'/><circle cx='256' cy='256' r='38' fill='%233b82f6'/></svg>",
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
      "icons": [{ "src": "data:image/svg+xml,<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 96 96'><rect width='96' height='96' rx='20' fill='%2313161d'/><rect x='20' y='20' width='24' height='24' fill='%233b82f6'/><rect x='52' y='20' width='24' height='24' fill='%233b82f6'/><rect x='20' y='52' width='24' height='24' fill='%233b82f6'/><rect x='52' y='52' width='24' height='24' fill='%233b82f6'/></svg>", "sizes": "96x96" }]
    },
    {
      "name": "Trigger Swarm Consensus",
      "short_name": "Consensus",
      "description": "Trigger Theorem 43 Byzantine consensus resolution",
      "url": "/?action=consensus",
      "icons": [{ "src": "data:image/svg+xml,<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 96 96'><rect width='96' height='96' rx='20' fill='%2313161d'/><polygon points='48,16 78,76 18,76' fill='none' stroke='%2310b981' stroke-width='8'/></svg>", "sizes": "96x96" }]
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
        icon: payload.icon || 'data:image/svg+xml,<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100"><circle cx="50" cy="50" r="45" fill="%230b0c10" stroke="%233b82f6" stroke-width="6"/><text x="50" y="62" font-size="40" text-anchor="middle" fill="%233b82f6">P</text></svg>',
        badge: payload.badge || 'data:image/svg+xml,<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100"><circle cx="50" cy="50" r="45" fill="%233b82f6"/></svg>',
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
