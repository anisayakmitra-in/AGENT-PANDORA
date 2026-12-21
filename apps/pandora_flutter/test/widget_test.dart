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

      await tester.tap(find.text('Factory'));
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(const ValueKey('factory_chaos_btn')));
      await tester.pumpAndSettle();
      expect(find.text('Chaos Probe passed'), findsOneWidget);
      await tester.tap(find.byKey(const ValueKey('git_refresh_diff_btn')));
      await tester.pumpAndSettle();
      expect(find.text('diff --git a/Cargo.toml b/Cargo.toml'), findsOneWidget);

      await tester.tap(find.text('Models & Privacy'));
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
    expect(find.text('Pandora Cockpit'), findsOneWidget);

    await tester.tap(find.byKey(const ValueKey('locale_toggle')));
    await tester.pumpAndSettle();
    expect(find.text('প্যান্ডোরা ককপিট'), findsOneWidget);
  });
}
