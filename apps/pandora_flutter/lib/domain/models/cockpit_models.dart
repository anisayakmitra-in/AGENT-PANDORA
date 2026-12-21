// Copyright (c) 2026 AGENT-PANDORA Contributors
// Licensed under GPL-3.0-or-later

class CockpitPanel {
  const CockpitPanel({
    required this.kind,
    required this.title,
    required this.health,
  });

  final String kind;
  final String title;
  final String health;

  factory CockpitPanel.fromJson(Map<String, dynamic> json) {
    return CockpitPanel(
      kind: (json['kind'] ?? 'panel').toString(),
      title: (json['title'] ?? json['kind'] ?? 'Panel').toString(),
      health: (json['health'] ?? 'Healthy').toString(),
    );
  }
}

class CockpitTelemetry {
  const CockpitTelemetry({
    required this.panelCount,
    required this.healthyPanels,
    required this.jepaSurprise,
    required this.jepaVicregLoss,
    required this.panels,
  });

  final int panelCount;
  final int healthyPanels;
  final double jepaSurprise;
  final double jepaVicregLoss;
  final List<CockpitPanel> panels;

  factory CockpitTelemetry.fromJson(Map<String, dynamic> json) {
    final rawPanels = (json['panels'] as List<dynamic>? ?? const []);
    return CockpitTelemetry(
      panelCount: (json['panel_count'] as num?)?.toInt() ?? rawPanels.length,
      healthyPanels: (json['healthy_panels'] as num?)?.toInt() ?? 0,
      jepaSurprise: (json['jepa_surprise'] as num?)?.toDouble() ?? 0.0,
      jepaVicregLoss: (json['jepa_vicreg_loss'] as num?)?.toDouble() ?? 0.0,
      panels: rawPanels
          .whereType<Map<String, dynamic>>()
          .map(CockpitPanel.fromJson)
          .toList(growable: false),
    );
  }
}

class ChatTurnRecord {
  const ChatTurnRecord({
    required this.role,
    required this.content,
    this.turns = 0,
    this.toolCalls = 0,
    this.toolsUsed = const [],
  });

  final String role;
  final String content;
  final int turns;
  final int toolCalls;
  final List<String> toolsUsed;

  factory ChatTurnRecord.fromJson(Map<String, dynamic> json) {
    return ChatTurnRecord(
      role: (json['role'] ?? 'assistant').toString(),
      content: (json['content'] ?? '').toString(),
      turns: (json['turns'] as num?)?.toInt() ?? 0,
      toolCalls: (json['tool_calls'] as num?)?.toInt() ?? 0,
      toolsUsed: (json['tools_used'] as List<dynamic>? ?? const [])
          .map((e) => e.toString())
          .toList(growable: false),
    );
  }
}

class WorkspaceEntry {
  const WorkspaceEntry({
    required this.name,
    required this.relPath,
    required this.isDir,
    required this.sizeBytes,
  });

  final String name;
  final String relPath;
  final bool isDir;
  final int sizeBytes;

  factory WorkspaceEntry.fromJson(Map<String, dynamic> json) {
    return WorkspaceEntry(
      name: (json['name'] ?? '').toString(),
      relPath: (json['rel_path'] ?? '').toString(),
      isDir: json['is_dir'] == true,
      sizeBytes: (json['size_bytes'] as num?)?.toInt() ?? 0,
    );
  }
}

class FactoryRunRecord {
  const FactoryRunRecord({
    required this.runId,
    required this.taskKind,
    required this.status,
    required this.checksPassed,
    required this.summary,
  });

  final int runId;
  final String taskKind;
  final String status;
  final bool checksPassed;
  final String summary;

  factory FactoryRunRecord.fromJson(Map<String, dynamic> json) {
    return FactoryRunRecord(
      runId: (json['run_id'] as num?)?.toInt() ?? 0,
      taskKind: (json['task_kind'] ?? '').toString(),
      status: (json['status'] ?? '').toString(),
      checksPassed: json['checks_passed'] == true,
      summary: (json['summary'] ?? '').toString(),
    );
  }
}

class ProviderPublicInfo {
  const ProviderPublicInfo({
    required this.protocol,
    required this.modelId,
    required this.baseUrl,
    required this.hasApiKey,
  });

  final String protocol;
  final String modelId;
  final String baseUrl;
  final bool hasApiKey;

  factory ProviderPublicInfo.fromJson(Map<String, dynamic> json) {
    return ProviderPublicInfo(
      protocol: (json['protocol'] ?? 'ollama').toString(),
      modelId: (json['model_id'] ?? 'qwen2.5-coder:7b').toString(),
      baseUrl: (json['base_url'] ?? 'http://127.0.0.1:11434/v1').toString(),
      hasApiKey: json['has_api_key'] == true,
    );
  }
}

class GitReviewSnapshot {
  const GitReviewSnapshot({
    required this.statusLines,
    required this.diffText,
  });

  final List<String> statusLines;
  final String diffText;

  factory GitReviewSnapshot.fromJson(Map<String, dynamic> json) {
    return GitReviewSnapshot(
      statusLines: (json['status_lines'] as List<dynamic>? ?? const [])
          .map((e) => e.toString())
          .toList(growable: false),
      diffText: (json['diff_text'] ?? '').toString(),
    );
  }
}

class StudioStateSnapshot {
  const StudioStateSnapshot({
    required this.workspaceRoot,
    required this.provider,
    required this.cockpit,
    required this.chatHistory,
    required this.factoryRuns,
    this.activeSession = 'default',
    this.sessionIds = const ['default'],
  });

  final String workspaceRoot;
  final ProviderPublicInfo provider;
  final CockpitTelemetry cockpit;
  final List<ChatTurnRecord> chatHistory;
  final List<FactoryRunRecord> factoryRuns;
  final String activeSession;
  final List<String> sessionIds;

  factory StudioStateSnapshot.fromJson(Map<String, dynamic> json) {
    final sessions = (json['session_ids'] as List<dynamic>? ?? const ['default'])
        .map((e) => e.toString())
        .toList(growable: false);
    return StudioStateSnapshot(
      workspaceRoot: (json['workspace_root'] ?? '').toString(),
      provider: ProviderPublicInfo.fromJson(
        (json['provider'] as Map<String, dynamic>?) ?? const {},
      ),
      cockpit: CockpitTelemetry.fromJson(
        (json['cockpit'] as Map<String, dynamic>?) ?? json,
      ),
      chatHistory: (json['chat_history'] as List<dynamic>? ?? const [])
          .whereType<Map<String, dynamic>>()
          .map(ChatTurnRecord.fromJson)
          .toList(growable: false),
      factoryRuns: (json['factory_runs'] as List<dynamic>? ?? const [])
          .whereType<Map<String, dynamic>>()
          .map(FactoryRunRecord.fromJson)
          .toList(growable: false),
      activeSession: (json['active_session'] ?? 'default').toString(),
      sessionIds: sessions.isEmpty ? const ['default'] : sessions,
    );
  }
}
