// Copyright (c) 2026 AGENT-PANDORA Contributors
// Licensed under GPL-3.0-or-later

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:pandora_flutter/data/repositories/cockpit_repository.dart';
import 'package:pandora_flutter/data/services/cockpit_http_service.dart';
import 'package:pandora_flutter/domain/models/cockpit_models.dart';
import 'package:pandora_flutter/main.dart';
import 'package:pandora_flutter/ui/features/mission_control/view_models/mission_control_vm.dart';

class _FakeCockpitRepo extends CockpitRepository {
  _FakeCockpitRepo() : super(service: CockpitHttpService());

  final Map<String, List<ChatTurnRecord>> _sessions = {'default': []};
  String _activeSession = 'default';
  String _fileContent = '[package]\nname = "pandora"';

  @override
  Future<StudioStateSnapshot> loadStudioState() async {
    return StudioStateSnapshot(
      workspaceRoot: '/workspace',
      provider: const ProviderPublicInfo(
        protocol: 'ollama',
        modelId: 'qwen2.5-coder:7b',
        baseUrl: 'http://127.0.0.1:11434/v1',
        hasApiKey: false,
      ),
      cockpit: const CockpitTelemetry(
        panelCount: 12,
        healthyPanels: 12,
        jepaSurprise: 0.425,
        jepaVicregLoss: 0.0123,
        panels: [
          CockpitPanel(
            kind: 'JepaWorldModel',
            title: 'JEPA World Model',
            health: 'Healthy',
          ),
          CockpitPanel(
            kind: 'FactoryContainment',
            title: 'Factory Containment',
            health: 'Healthy',
          ),
        ],
      ),
      chatHistory: List.unmodifiable(_sessions[_activeSession] ?? const []),
      factoryRuns: const [],
      activeSession: _activeSession,
      sessionIds: _sessions.keys.toList(growable: false),
    );
  }

  @override
  Future<StudioStateSnapshot> selectSession(String sessionId) async {
    _activeSession = sessionId;
    _sessions.putIfAbsent(sessionId, () => []);
    return loadStudioState();
  }

  @override
  Future<String> readWorkspaceFile(String relPath) async => _fileContent;

  @override
  Future<String> writeWorkspaceFile(String relPath, String content) async {
    _fileContent = content;
    return 'Saved $relPath';
  }

  @override
  Future<GitReviewSnapshot> getGitReview() async {
    return const GitReviewSnapshot(
      statusLines: ['M Cargo.toml'],
      diffText: 'diff --git a/Cargo.toml b/Cargo.toml',
    );
  }

  @override
  Future<String> commitGitChanges(String message) async {
    return 'Committed: $message';
  }

  @override
  Future<List<WorkspaceEntry>> listWorkspace(String relPath) async {
    return const [
      WorkspaceEntry(
        name: 'Cargo.toml',
        relPath: 'Cargo.toml',
        isDir: false,
        sizeBytes: 512,
      ),
    ];
  }

  @override
  Future<StudioStateSnapshot> sendChat(String prompt) async {
    final turns = _sessions.putIfAbsent(_activeSession, () => []);
    turns.add(ChatTurnRecord(role: 'user', content: prompt));
    turns.add(
      ChatTurnRecord(
        role: 'assistant',
        content: 'Reply to: $prompt',
        turns: 1,
        toolCalls: 0,
      ),
    );
    return loadStudioState();
  }

  @override
  Future<FactoryRunRecord> runFactoryTask(String taskKind) async {
    return FactoryRunRecord(
      runId: 1,
      taskKind: taskKind,
      status: 'passed',
      checksPassed: true,
      summary: 'Chaos Probe passed',
    );
  }

  @override
  Future<ProviderPublicInfo> configureProvider({
    required String protocol,
    required String modelId,
    required String baseUrl,
    required String apiKey,
  }) async {
    return ProviderPublicInfo(
      protocol: protocol,
      modelId: modelId,
      baseUrl: baseUrl,
      hasApiKey: apiKey.isNotEmpty,
    );
  }

  final List<Map<String, dynamic>> _dots = [
    {
      'dot_id': 'dot-sec-1',
      'name': 'Sentinel',
      'goal': 'Audit auth flows',
      'state': 'paused',
      'pending_takeover': {'reason': 'confirm write'},
      'flight_log': [
        {'step': 1},
      ],
    },
  ];
  final List<Map<String, dynamic>> _packs = [
    {
      'pack_id': 'security-audit',
      'display_name': 'Security Audit',
      'enabled': false,
    },
  ];

  @override
  Future<List<Map<String, dynamic>>> loadDots() async =>
      _dots.map((e) => Map<String, dynamic>.from(e)).toList();

  @override
  Future<List<Map<String, dynamic>>> loadVerticalPlugins() async =>
      _packs.map((e) => Map<String, dynamic>.from(e)).toList();

  @override
  Future<Map<String, dynamic>> loadBrowserStatus() async => {
    'gecko_binary': null,
    'tor_socks_port': 9050,
  };

  @override
  Future<Map<String, dynamic>> spawnDot(String name, String goal) async {
    final dot = {
      'dot_id': 'dot-${_dots.length + 1}',
      'name': name,
      'goal': goal,
      'state': 'running',
      'flight_log': <Map<String, dynamic>>[],
    };
    _dots.add(dot);
    return {'dot': dot};
  }

  @override
  Future<Map<String, dynamic>> pauseDot(String dotId) async {
    for (final d in _dots) {
      if (d['dot_id'] == dotId) d['state'] = 'paused';
    }
    return {'ok': true};
  }

  @override
  Future<Map<String, dynamic>> resumeDot(String dotId) async {
    for (final d in _dots) {
      if (d['dot_id'] == dotId) d['state'] = 'running';
    }
    return {'ok': true};
  }

  @override
  Future<Map<String, dynamic>> toggleVerticalPlugin(
    String packId,
    bool enabled,
  ) async {
    for (final p in _packs) {
      if (p['pack_id'] == packId) p['enabled'] = enabled;
    }
    return {'ok': true};
  }

  @override
  Future<Map<String, dynamic>> checkBrowserUrl(String url) async => {
    'allowed': true,
    'target': {'canonical_url': url, 'is_onion_v3': url.contains('.onion')},
  };

  @override
  Future<Map<String, dynamic>> loadPanoptikonScan() async => {
    'panoptes_score': 980,
    'passed': 30,
    'warned': 1,
    'blocked': 0,
  };

  @override
  Future<Map<String, dynamic>> loadPanoptikonPins() async => {
    'pins': [
      {'rel_path': 'Cargo.toml', 'sha256': 'abc123'},
    ],
    'drifts': const [],
  };

  @override
  Future<Map<String, dynamic>> pinPanoptikonFile(String relPath) async => {
    'pins': [
      {'rel_path': relPath, 'sha256': 'abc123'},
    ],
    'drifts': const [],
  };

  @override
  Future<Map<String, dynamic>> loadPanoptikonLedger() async => {
    'chain_intact': true,
    'checked': 1,
    'entries': const [],
  };

  @override
  Future<Map<String, dynamic>> inspectPatchTransaction(String txId) async => {
    'tx_id': txId,
    'unified_diff': '',
  };
}

void main() {
  testWidgets(
    'renders KPIs, runs Chat, Workspace, Factory, and confirms Privacy purge',
    (tester) async {
      tester.view.physicalSize = const Size(1280, 800);
      tester.view.devicePixelRatio = 1.0;
      addTearDown(tester.view.resetPhysicalSize);

      final vm = MissionControlViewModel(repository: _FakeCockpitRepo());
      await vm.refresh();

      await tester.pumpWidget(PandoraCockpitApp(viewModel: vm));
      await tester.pumpAndSettle();

      expect(find.byType(NavigationRail), findsOneWidget);
      expect(find.text('12/12'), findsOneWidget);
      expect(find.text('0.425'), findsOneWidget);
      expect(find.text('100%'), findsOneWidget);

      await tester.tap(find.text('Chat'));
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(const ValueKey('new_session_chip')));
      await tester.pumpAndSettle();
      await tester.enterText(
        find.byKey(const ValueKey('chat_prompt_field')),
        'hello pandora',
      );
      await tester.tap(find.byKey(const ValueKey('chat_send_button')));
      await tester.pumpAndSettle();
      expect(find.text('Reply to: hello pandora'), findsOneWidget);

      await tester.tap(find.text('Workspace'));
      await tester.pumpAndSettle();
      expect(find.text('Cargo.toml'), findsOneWidget);
      await tester.tap(find.text('Cargo.toml'));
      await tester.pumpAndSettle();
      await tester.enterText(
        find.byKey(const ValueKey('file_editor_field')),
        'edited-cargo',
      );
      await tester.tap(find.byKey(const ValueKey('file_editor_save_btn')));
      await tester.pumpAndSettle();

      await tester.tap(find.text('Tasks'));
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(const ValueKey('factory_chaos_btn')));
      await tester.pumpAndSettle();
      expect(find.text('Chaos Probe passed'), findsOneWidget);
      await tester.tap(find.byKey(const ValueKey('git_refresh_diff_btn')));
      await tester.pumpAndSettle();
      expect(find.text('diff --git a/Cargo.toml b/Cargo.toml'), findsOneWidget);

      await tester.tap(find.text('Settings'));
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(const ValueKey('purge_button')));
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(const ValueKey('confirm_purge_button')));
      await tester.pumpAndSettle();
      expect(find.byKey(const ValueKey('purged_notice')), findsOneWidget);
    },
  );

  testWidgets('toggles EN/BN locale live and uses NavigationBar on mobile', (
    tester,
  ) async {
    tester.view.physicalSize = const Size(400, 800);
    tester.view.devicePixelRatio = 1.0;
    addTearDown(tester.view.resetPhysicalSize);

    final vm = MissionControlViewModel(repository: _FakeCockpitRepo());
    await vm.refresh();

    await tester.pumpWidget(PandoraCockpitApp(viewModel: vm));
    await tester.pumpAndSettle();

    expect(find.byType(NavigationBar), findsOneWidget);
    expect(find.text('Pandora Studio'), findsOneWidget);

    await tester.tap(find.byKey(const ValueKey('locale_toggle')));
    await tester.pumpAndSettle();
    expect(find.text('প্যান্ডোরা স্টুডিও'), findsOneWidget);
  });

  testWidgets(
    'mobile 390x844 theme toggle, takeover badge, validation, plugin Undo, and URL check',
    (tester) async {
      tester.view.physicalSize = const Size(390, 844);
      tester.view.devicePixelRatio = 1.0;
      addTearDown(tester.view.resetPhysicalSize);

      final vm = MissionControlViewModel(repository: _FakeCockpitRepo());
      await vm.refresh();
      await vm.refreshDotsAndPlugins();

      await tester.pumpWidget(PandoraCockpitApp(viewModel: vm));
      await tester.pumpAndSettle();

      // 1. Theme toggle switches dark -> light
      final beforeCtx = tester.element(find.byKey(const ValueKey('theme_toggle')));
      expect(Theme.of(beforeCtx).brightness, Brightness.dark);
      await tester.tap(find.byKey(const ValueKey('theme_toggle')));
      await tester.pumpAndSettle();
      final afterCtx = tester.element(find.byKey(const ValueKey('theme_toggle')));
      expect(Theme.of(afterCtx).brightness, Brightness.light);

      // Scroll down to Ops Deck
      await tester.scrollUntilVisible(
        find.textContaining('[TAKEOVER]'),
        200,
        scrollable: find.byType(Scrollable).first,
      );
      await tester.pumpAndSettle();

      // 2. Pending takeover rendered
      expect(find.textContaining('[TAKEOVER]'), findsOneWidget);

      // 3. Inline validation error on short dot name
      await tester.ensureVisible(find.byKey(const ValueKey('dot_name_input')));
      await tester.pumpAndSettle();
      await tester.enterText(find.byKey(const ValueKey('dot_name_input')), 'A');
      await tester.enterText(
        find.byKey(const ValueKey('dot_goal_input')),
        'Audit',
      );
      await tester.ensureVisible(find.byKey(const ValueKey('dot_spawn_button')));
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(const ValueKey('dot_spawn_button')));
      await tester.pumpAndSettle();
      expect(find.textContaining('at least 2 characters'), findsWidgets);

      // 4. Optimistic plugin toggle + Undo SnackBar
      final packChip = find.widgetWithText(FilterChip, 'Security Audit');
      await tester.scrollUntilVisible(
        packChip,
        150,
        scrollable: find.byType(Scrollable).first,
      );
      await tester.ensureVisible(packChip);
      await tester.pumpAndSettle();
      await tester.tap(packChip);
      await tester.pumpAndSettle();
      expect(find.text('Undo'), findsOneWidget);
      expect(tester.widget<FilterChip>(packChip).selected, isTrue);
      await tester.tap(find.text('Undo'));
      await tester.pumpAndSettle();
      expect(tester.widget<FilterChip>(packChip).selected, isFalse);

      // 5. Gecko URL check verdict
      await tester.ensureVisible(find.byKey(const ValueKey('browser_url_input')));
      await tester.pumpAndSettle();
      await tester.enterText(
        find.byKey(const ValueKey('browser_url_input')),
        'https://example.com',
      );
      await tester.ensureVisible(
        find.byKey(const ValueKey('browser_check_button')),
      );
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(const ValueKey('browser_check_button')));
      await tester.pumpAndSettle();
      expect(find.textContaining('CLEARNET OK'), findsOneWidget);
    },
  );

  testWidgets('Tasks tab scans PANOPTIKON 31 modules and displays score', (
    tester,
  ) async {
    tester.view.physicalSize = const Size(1280, 800);
    tester.view.devicePixelRatio = 1.0;
    addTearDown(tester.view.resetPhysicalSize);

    final vm = MissionControlViewModel(repository: _FakeCockpitRepo());
    await vm.refresh();
    await tester.pumpWidget(PandoraCockpitApp(viewModel: vm));
    await tester.pumpAndSettle();

    await tester.tap(find.text('Tasks'));
    await tester.pumpAndSettle();
    final scanBtn = find.byKey(const ValueKey('refresh_panoptikon_btn'));
    await tester.ensureVisible(scanBtn);
    await tester.pumpAndSettle();
    await tester.tap(scanBtn);
    await tester.pumpAndSettle();
    expect(find.textContaining('PANOPTES: 980/1000'), findsOneWidget);
    expect(find.textContaining('Pinned invariants: 1'), findsOneWidget);
  });
}
