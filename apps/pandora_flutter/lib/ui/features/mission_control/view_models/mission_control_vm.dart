// Copyright (c) 2026 AGENT-PANDORA Contributors
// Licensed under GPL-3.0-or-later

import 'package:material_ui/material_ui.dart';

import '../../../../data/repositories/cockpit_repository.dart';
import '../../../../domain/models/cockpit_models.dart';
import '../../../../src/native/pandora_native.dart';

class MissionControlViewModel extends ChangeNotifier {
  MissionControlViewModel({required this.repository, Locale? initialLocale})
    : _locale = initialLocale;

  final CockpitRepository repository;

  CockpitTelemetry? _telemetry;
  List<ChatTurnRecord> _chatHistory = const [];
  List<WorkspaceEntry> _workspaceEntries = const [];
  List<FactoryRunRecord> _factoryRuns = const [];
  String _activeSession = 'default';
  List<String> _sessionIds = const ['default'];
  GitReviewSnapshot? _gitReview;
  String? _gitCommitStatus;
  ProviderPublicInfo _provider = const ProviderPublicInfo(
    protocol: 'ollama',
    modelId: 'qwen2.5-coder:7b',
    baseUrl: 'http://127.0.0.1:11434/v1',
    hasApiKey: false,
  );
  String _currentRelPath = '';
  bool _loading = false;
  bool _sendingChat = false;
  bool _runningFactory = false;
  bool _providerSaved = false;
  String? _error;
  bool _localDataPurged = false;
  String _searchQuery = '';
  bool _onlyHealthy = false;
  List<Map<String, dynamic>> _dots = const [];
  List<Map<String, dynamic>> _patchTransactions = const [];
  List<Map<String, dynamic>> _acpHarnesses = const [];
  List<Map<String, dynamic>> _handoffs = const [];
  List<Map<String, dynamic>> _verticalPacks = const [];
  Map<String, dynamic>? _browserStatus;
  Map<String, dynamic>? _panoptikonScan;
  Map<String, dynamic>? _panoptikonPins;
  Map<String, dynamic>? _panoptikonLedger;
  Map<String, dynamic>? _inspectedTx;
  Map<String, dynamic>? _reliabilityStatus;
  Map<String, dynamic>? _sanjayStatus;
  Map<String, dynamic>? _panoptikonStatus;
  Map<String, dynamic>? _sanjayPafm;
  Map<String, dynamic>? _babelResult;
  Map<String, dynamic>? _gorgonTrend;
  Map<String, dynamic>? _txReadiness;
  Map<String, dynamic>? _molochPreflight;
  Map<String, dynamic>? _sanjayBus;
  Map<String, dynamic>? _sanjayGovernance;
  Map<String, dynamic>? _panoptikonPinsStatus;
  Map<String, dynamic>? _sanjayCommand;
  Map<String, dynamic>? _sanjayResilience;
  Map<String, dynamic>? _panoptikonSummary;
  Map<String, dynamic>? _panoptikonLayers;
  Map<String, dynamic>? _panoptikonModules;
  Map<String, dynamic>? _sanjaySentinel;
  Map<String, dynamic>? _reliabilityThresholds;
  Map<String, dynamic>? _sanjayParagon;
  String? _dotsFeedback;
  bool _dotsFeedbackIsError = false;
  String? _browserCheckResult;
  bool? _browserCheckAllowed;
  Locale? _locale;
  late final ValueNotifier<Locale?> localeNotifier = ValueNotifier<Locale?>(
    _locale,
  );
  ThemeMode _themeMode = ThemeMode.dark;
  late final ValueNotifier<ThemeMode> themeModeNotifier =
      ValueNotifier<ThemeMode>(_themeMode);

  CockpitTelemetry? get telemetry => _telemetry;
  List<ChatTurnRecord> get chatHistory => _chatHistory;
  List<WorkspaceEntry> get workspaceEntries => _workspaceEntries;
  List<FactoryRunRecord> get factoryRuns => _factoryRuns;
  String get activeSession => _activeSession;
  List<String> get sessionIds => _sessionIds;
  GitReviewSnapshot? get gitReview => _gitReview;
  String? get gitCommitStatus => _gitCommitStatus;
  ProviderPublicInfo get provider => _provider;
  String get currentRelPath => _currentRelPath;
  bool get loading => _loading;
  bool get sendingChat => _sendingChat;
  bool get runningFactory => _runningFactory;
  bool get providerSaved => _providerSaved;
  String? get error => _error;
  bool get localDataPurged => _localDataPurged;
  String get searchQuery => _searchQuery;
  bool get onlyHealthy => _onlyHealthy;
  List<Map<String, dynamic>> get dots => _dots;
  List<Map<String, dynamic>> get patchTransactions => _patchTransactions;
  List<Map<String, dynamic>> get acpHarnesses => _acpHarnesses;
  List<Map<String, dynamic>> get handoffs => _handoffs;
  List<Map<String, dynamic>> get verticalPacks => _verticalPacks;
  Map<String, dynamic>? get browserStatus => _browserStatus;
  String? get dotsFeedback => _dotsFeedback;
  bool get dotsFeedbackIsError => _dotsFeedbackIsError;
  String? get browserCheckResult => _browserCheckResult;
  bool? get browserCheckAllowed => _browserCheckAllowed;
  Locale? get locale => _locale;
  ThemeMode get themeMode => _themeMode;

  @override
  void dispose() {
    localeNotifier.dispose();
    themeModeNotifier.dispose();
    super.dispose();
  }

  double get healthScorePercent {
    final t = _telemetry;
    if (t == null) return 0.0;
    return pandoraCockpitHealthScore(t.healthyPanels, t.panelCount);
  }

  List<CockpitPanel> filteredPanels({bool jepaOnly = false}) {
    final panels = _telemetry?.panels ?? const <CockpitPanel>[];
    final q = _searchQuery.trim().toLowerCase();
    return panels.where((p) {
      if (jepaOnly && !p.kind.contains('Jepa')) return false;
      if (_onlyHealthy && p.health.toLowerCase() != 'healthy') return false;
      if (q.isEmpty) return true;
      return p.title.toLowerCase().contains(q) ||
          p.kind.toLowerCase().contains(q);
    }).toList();
  }

  void setSearchQuery(String query) {
    if (_searchQuery == query) return;
    _searchQuery = query;
    notifyListeners();
  }

  void setOnlyHealthy(bool value) {
    if (_onlyHealthy == value) return;
    _onlyHealthy = value;
    notifyListeners();
  }

  void toggleLocale() {
    _locale = _locale?.languageCode == 'bn'
        ? const Locale('en')
        : const Locale('bn');
    localeNotifier.value = _locale;
    notifyListeners();
  }

  void toggleThemeMode() {
    _themeMode =
        _themeMode == ThemeMode.dark ? ThemeMode.light : ThemeMode.dark;
    themeModeNotifier.value = _themeMode;
    notifyListeners();
  }

  Future<void> refresh() async {
    _loading = true;
    _error = null;
    _localDataPurged = false;
    notifyListeners();
    try {
      final results = await Future.wait<Object>([
        repository.loadStudioState(),
        repository.listWorkspace(_currentRelPath),
      ]);
      final studio = results[0] as StudioStateSnapshot;
      final workspace = results[1] as List<WorkspaceEntry>;
      _telemetry = studio.cockpit;
      _chatHistory = studio.chatHistory;
      _factoryRuns = studio.factoryRuns;
      _activeSession = studio.activeSession;
      _sessionIds = studio.sessionIds;
      _provider = studio.provider;
      _workspaceEntries = workspace;
    } catch (_) {
      try {
        _telemetry = await repository.loadTelemetry();
      } catch (e) {
        _error = e.toString();
      }
    } finally {
      _loading = false;
      notifyListeners();
    }
  }

  Future<void> openWorkspaceDir(String relPath) async {
    _loading = true;
    _error = null;
    notifyListeners();
    try {
      _workspaceEntries = await repository.listWorkspace(relPath);
      _currentRelPath = relPath;
    } catch (e) {
      _error = e.toString();
    } finally {
      _loading = false;
      notifyListeners();
    }
  }

  Future<void> navigateWorkspaceUp() async {
    if (_currentRelPath.isEmpty) return;
    final parts = _currentRelPath.split('/').where((s) => s.isNotEmpty).toList();
    if (parts.isNotEmpty) {
      parts.removeLast();
    }
    await openWorkspaceDir(parts.join('/'));
  }

  Future<void> sendChat(String prompt) async {
    final trimmed = prompt.trim();
    if (trimmed.isEmpty) return;
    _sendingChat = true;
    _error = null;
    notifyListeners();
    try {
      final studio = await repository.sendChat(trimmed);
      _telemetry = studio.cockpit;
      _chatHistory = studio.chatHistory;
    } catch (e) {
      _error = e.toString();
    } finally {
      _sendingChat = false;
      notifyListeners();
    }
  }

  Future<void> selectSession(String sessionId) async {
    _loading = true;
    _error = null;
    notifyListeners();
    try {
      final studio = await repository.selectSession(sessionId);
      _telemetry = studio.cockpit;
      _chatHistory = studio.chatHistory;
      _activeSession = studio.activeSession;
      _sessionIds = studio.sessionIds;
    } catch (e) {
      _error = e.toString();
    } finally {
      _loading = false;
      notifyListeners();
    }
  }

  Future<String> readWorkspaceFile(String relPath) {
    return repository.readWorkspaceFile(relPath);
  }

  Future<String> writeWorkspaceFile(String relPath, String content) {
    return repository.writeWorkspaceFile(relPath, content);
  }

  Future<void> refreshHarnessesAndHandoffs() async {
    _error = null;
    notifyListeners();
    try {
      _acpHarnesses = await repository.loadAcpHarnesses();
      _handoffs = await repository.loadHandoffs();
    } catch (e) {
      _error = e.toString();
    } finally {
      notifyListeners();
    }
  }

  Future<void> createHandoff(String toHarness, String goal) async {
    _error = null;
    notifyListeners();
    try {
      await repository.createHandoff(toHarness, goal);
      _handoffs = await repository.loadHandoffs();
    } catch (e) {
      _error = e.toString();
    } finally {
      notifyListeners();
    }
  }

  Future<void> refreshPatchTransactions() async {
    _error = null;
    notifyListeners();
    try {
      _patchTransactions = await repository.loadPatchTransactions();
    } catch (e) {
      _error = e.toString();
    } finally {
      notifyListeners();
    }
  }

  Future<void> rollbackPatchTransaction(String txId) async {
    _error = null;
    notifyListeners();
    try {
      await repository.rollbackPatchTransaction(txId);
      _patchTransactions = await repository.loadPatchTransactions();
    } catch (e) {
      _error = e.toString();
    } finally {
      notifyListeners();
    }
  }

  Future<void> refreshGitReview() async {
    _error = null;
    notifyListeners();
    try {
      _gitReview = await repository.getGitReview();
    } catch (e) {
      _error = e.toString();
    } finally {
      notifyListeners();
    }
  }

  Future<void> commitGitChanges(String message) async {
    _error = null;
    _gitCommitStatus = null;
    notifyListeners();
    try {
      _gitCommitStatus = await repository.commitGitChanges(message);
      _gitReview = await repository.getGitReview();
    } catch (e) {
      _error = e.toString();
    } finally {
      notifyListeners();
    }
  }

  Future<void> runFactoryTask(String taskKind) async {
    _runningFactory = true;
    _error = null;
    notifyListeners();
    try {
      final rec = await repository.runFactoryTask(taskKind);
      _factoryRuns = [..._factoryRuns, rec];
    } catch (e) {
      _error = e.toString();
    } finally {
      _runningFactory = false;
      notifyListeners();
    }
  }

  Future<void> saveProvider({
    required String protocol,
    required String modelId,
    required String baseUrl,
    required String apiKey,
  }) async {
    _providerSaved = false;
    _error = null;
    notifyListeners();
    try {
      _provider = await repository.configureProvider(
        protocol: protocol,
        modelId: modelId,
        baseUrl: baseUrl,
        apiKey: apiKey,
      );
      _providerSaved = true;
    } catch (e) {
      _error = e.toString();
    } finally {
      notifyListeners();
    }
  }

  void markLocalDataPurged() {
    _telemetry = null;
    _chatHistory = const [];
    _factoryRuns = const [];
    _dots = const [];
    _verticalPacks = const [];
    _browserStatus = null;
    _dotsFeedback = null;
    _dotsFeedbackIsError = false;
    _browserCheckResult = null;
    _browserCheckAllowed = null;
    _localDataPurged = true;
    notifyListeners();
  }

  void _setDotsFeedback(String message, {bool isError = false}) {
    _dotsFeedback = message;
    _dotsFeedbackIsError = isError;
    notifyListeners();
  }

  Future<void> refreshDotsAndPlugins() async {
    try {
      final results = await Future.wait<Object>([
        repository.loadDots(),
        repository.loadVerticalPlugins(),
        repository.loadBrowserStatus(),
      ]);
      _dots = results[0] as List<Map<String, dynamic>>;
      _verticalPacks = results[1] as List<Map<String, dynamic>>;
      _browserStatus = results[2] as Map<String, dynamic>;
      if (_dotsFeedbackIsError) {
        _dotsFeedback = null;
        _dotsFeedbackIsError = false;
      }
      notifyListeners();
    } catch (_) {
      _setDotsFeedback(
        'Dots bridge offline or unsupported on current endpoint.',
        isError: true,
      );
    }
  }

  Future<void> spawnDot(String name, String goal) async {
    final n = name.trim();
    final g = goal.trim();
    if (n.length < 2) {
      _setDotsFeedback(
        'Dot name must be at least 2 characters.',
        isError: true,
      );
      return;
    }
    if (g.length < 3) {
      _setDotsFeedback(
        'Dot goal must be at least 3 characters.',
        isError: true,
      );
      return;
    }
    try {
      final res = await repository.spawnDot(n, g);
      final dot = res['dot'] as Map<String, dynamic>?;
      _setDotsFeedback('Spawned ${dot?['dot_id'] ?? n}.');
      await refreshDotsAndPlugins();
    } catch (e) {
      _setDotsFeedback('Spawn failed: $e', isError: true);
    }
  }

  Future<void> pauseDot(String dotId) async {
    if (dotId.isEmpty) return;
    try {
      await repository.pauseDot(dotId);
      _setDotsFeedback('Paused $dotId.');
      await refreshDotsAndPlugins();
    } catch (e) {
      _setDotsFeedback('Pause failed: $e', isError: true);
    }
  }

  Future<void> resumeDot(String dotId) async {
    if (dotId.isEmpty) return;
    try {
      await repository.resumeDot(dotId);
      _setDotsFeedback('Resumed $dotId.');
      await refreshDotsAndPlugins();
    } catch (e) {
      _setDotsFeedback('Resume failed: $e', isError: true);
    }
  }

  Future<void> redirectDot(String dotId, String instruction) async {
    if (dotId.isEmpty || instruction.trim().isEmpty) return;
    try {
      await repository.redirectDot(dotId, instruction);
      _setDotsFeedback('Redirected $dotId.');
      await refreshDotsAndPlugins();
    } catch (e) {
      _setDotsFeedback('Redirect failed: $e', isError: true);
    }
  }

  Future<void> approveDotTakeover(String dotId) async {
    if (dotId.isEmpty) return;
    try {
      await repository.approveDotTakeover(dotId);
      _setDotsFeedback('Approved takeover for $dotId.');
      await refreshDotsAndPlugins();
    } catch (e) {
      _setDotsFeedback('Approve failed: $e', isError: true);
    }
  }

  Future<void> verifyDotLog(String dotId) async {
    if (dotId.isEmpty) return;
    try {
      final res = await repository.verifyDotLog(dotId);
      final valid = res['valid'] == true;
      final steps = res['steps'] ?? 0;
      _setDotsFeedback(
        '$dotId flight log: ${valid ? 'VERIFIED' : 'TAMPERED'} ($steps steps).',
        isError: !valid,
      );
    } catch (e) {
      _setDotsFeedback('Verify failed: $e', isError: true);
    }
  }

  Future<void> toggleVerticalPlugin(String packId, bool enabled) async {
    if (packId.isEmpty) return;
    final previous = _verticalPacks
        .map((p) => Map<String, dynamic>.from(p))
        .toList();
    _verticalPacks = _verticalPacks.map((p) {
      if ((p['pack_id'] ?? '').toString() == packId) {
        return {...p, 'enabled': enabled};
      }
      return p;
    }).toList();
    notifyListeners();
    try {
      await repository.toggleVerticalPlugin(packId, enabled);
      _setDotsFeedback(
        '$packId pack ${enabled ? 'enabled' : 'disabled'}.',
      );
      await refreshDotsAndPlugins();
    } catch (e) {
      _verticalPacks = previous;
      _setDotsFeedback('Toggle failed: $e', isError: true);
    }
  }

  Future<void> checkBrowserUrl(String rawUrl) async {
    final trimmed = rawUrl.trim();
    if (trimmed.isEmpty) {
      _browserCheckAllowed = false;
      _browserCheckResult = 'Enter an http:// or https:// URL first.';
      notifyListeners();
      return;
    }
    if (!trimmed.startsWith('http://') && !trimmed.startsWith('https://')) {
      _browserCheckAllowed = false;
      _browserCheckResult = 'URL must start with http:// or https://.';
      notifyListeners();
      return;
    }
    try {
      final res = await repository.checkBrowserUrl(trimmed);
      final allowed = res['allowed'] == true;
      _browserCheckAllowed = allowed;
      if (allowed) {
        final target = res['target'] as Map<String, dynamic>?;
        final isOnion = target?['is_onion_v3'] == true;
        final canonical = target?['canonical_url'] ?? trimmed;
        _browserCheckResult =
            '${isOnion ? 'TOR .ONION v3 (HITL REQUIRED)' : 'CLEARNET OK'} → $canonical';
      } else {
        _browserCheckResult = 'BLOCKED: ${res['error'] ?? 'invalid url'}';
      }
      notifyListeners();
    } catch (e) {
      _browserCheckAllowed = false;
      _browserCheckResult = 'Check failed: $e';
      notifyListeners();
    }
  }

  Map<String, dynamic>? get panoptikonScan => _panoptikonScan;
  Map<String, dynamic>? get panoptikonPins => _panoptikonPins;
  Map<String, dynamic>? get panoptikonLedger => _panoptikonLedger;
  Map<String, dynamic>? get inspectedTx => _inspectedTx;
  Map<String, dynamic>? get reliabilityStatus => _reliabilityStatus;
  Map<String, dynamic>? get sanjayStatus => _sanjayStatus;
  Map<String, dynamic>? get panoptikonStatus => _panoptikonStatus;
  Map<String, dynamic>? get sanjayPafm => _sanjayPafm;
  Map<String, dynamic>? get babelResult => _babelResult;
  Map<String, dynamic>? get gorgonTrend => _gorgonTrend;
  Map<String, dynamic>? get txReadiness => _txReadiness;
  Map<String, dynamic>? get molochPreflight => _molochPreflight;
  Map<String, dynamic>? get sanjayBus => _sanjayBus;
  Map<String, dynamic>? get sanjayGovernance => _sanjayGovernance;
  Map<String, dynamic>? get panoptikonPinsStatus => _panoptikonPinsStatus;
  Map<String, dynamic>? get sanjayCommand => _sanjayCommand;
  Map<String, dynamic>? get sanjayResilience => _sanjayResilience;
  Map<String, dynamic>? get panoptikonSummary => _panoptikonSummary;
  Map<String, dynamic>? get panoptikonLayers => _panoptikonLayers;
  Map<String, dynamic>? get panoptikonModules => _panoptikonModules;
  Map<String, dynamic>? get sanjaySentinel => _sanjaySentinel;
  Map<String, dynamic>? get reliabilityThresholds => _reliabilityThresholds;
  Map<String, dynamic>? get sanjayParagon => _sanjayParagon;

  Future<void> refreshSanjayParagon() async {
    try {
      _sanjayParagon = await repository.loadSanjayParagon();
      notifyListeners();
    } catch (e) {
      _error = 'SANJAY Paragon refresh failed: $e';
      notifyListeners();
    }
  }

  Future<void> refreshReliabilityThresholds() async {
    try {
      _reliabilityThresholds = await repository.loadReliabilityThresholds();
      notifyListeners();
    } catch (e) {
      _error = 'Reliability thresholds refresh failed: $e';
      notifyListeners();
    }
  }

  Future<void> refreshSanjaySentinel() async {
    try {
      _sanjaySentinel = await repository.loadSanjaySentinel();
      notifyListeners();
    } catch (e) {
      _error = 'SANJAY Sentinel refresh failed: $e';
      notifyListeners();
    }
  }

  Future<void> refreshPanoptikonModules() async {
    try {
      _panoptikonModules = await repository.loadPanoptikonModules();
      notifyListeners();
    } catch (e) {
      _error = 'Panoptikon modules refresh failed: $e';
      notifyListeners();
    }
  }

  Future<void> refreshPanoptikonLayers() async {
    try {
      _panoptikonLayers = await repository.loadPanoptikonLayers();
      notifyListeners();
    } catch (e) {
      _error = 'Panoptikon layers refresh failed: $e';
      notifyListeners();
    }
  }

  Future<void> refreshPanoptikonSummary() async {
    try {
      _panoptikonSummary = await repository.loadPanoptikonSummary();
      notifyListeners();
    } catch (e) {
      _error = 'Panoptikon summary refresh failed: $e';
      notifyListeners();
    }
  }

  Future<void> refreshSanjayCommandAndResilience() async {
    try {
      final results = await Future.wait<Map<String, dynamic>>([
        repository.loadSanjayCommand(),
        repository.loadSanjayResilience(),
      ]);
      _sanjayCommand = results[0];
      _sanjayResilience = results[1];
      notifyListeners();
    } catch (e) {
      _error = 'SANJAY Command/Resilience refresh failed: $e';
      notifyListeners();
    }
  }

  Future<void> refreshPanoptikonPinsStatus() async {
    try {
      _panoptikonPinsStatus = await repository.loadPanoptikonPinsStatus();
      notifyListeners();
    } catch (e) {
      _error = 'Panoptikon pins refresh failed: $e';
      notifyListeners();
    }
  }

  Future<void> refreshSanjayBusAndGovernance() async {
    try {
      final results = await Future.wait<Map<String, dynamic>>([
        repository.loadSanjayBus(),
        repository.loadSanjayGovernance(),
      ]);
      _sanjayBus = results[0];
      _sanjayGovernance = results[1];
      notifyListeners();
    } catch (e) {
      _error = 'SANJAY Bus/Governance refresh failed: $e';
      notifyListeners();
    }
  }

  Future<void> runMolochPreflight(
    String proposedAction, {
    bool operatorConfirmed = false,
    bool checkpointReady = false,
  }) async {
    try {
      _molochPreflight = await repository.checkMolochPreflight(
        proposedAction,
        operatorConfirmed: operatorConfirmed,
        checkpointReady: checkpointReady,
      );
      notifyListeners();
    } catch (e) {
      _error = 'MOLOCH preflight failed: $e';
      notifyListeners();
    }
  }

  Future<void> checkPatchTxReadiness(String txId) async {
    try {
      _txReadiness = await repository.checkTxReadiness(txId);
      notifyListeners();
    } catch (e) {
      _error = 'Tx readiness check failed: $e';
      notifyListeners();
    }
  }

  Future<void> refreshGorgonTrend() async {
    try {
      _gorgonTrend = await repository.loadGorgonTrend();
      notifyListeners();
    } catch (e) {
      _error = 'Gorgon trend refresh failed: $e';
      notifyListeners();
    }
  }

  Future<void> checkSanjayPafm({int impaired = 12}) async {
    try {
      _sanjayPafm = await repository.loadSanjayPafm(impaired: impaired);
      notifyListeners();
    } catch (e) {
      _error = 'PAFM probe failed: $e';
      notifyListeners();
    }
  }

  Future<void> normalizeBabelText(String text) async {
    final clean = text.trim();
    if (clean.isEmpty) return;
    try {
      _babelResult = await repository.normalizeBabel(clean);
      notifyListeners();
    } catch (e) {
      _error = 'Babel normalize failed: $e';
      notifyListeners();
    }
  }

  Future<void> refreshDefenseAndReliability() async {
    try {
      final results = await Future.wait<Map<String, dynamic>>([
        repository.loadReliabilityStatus(),
        repository.loadSanjayStatus(),
        repository.loadPanoptikonStatus(),
      ]);
      _reliabilityStatus = results[0];
      _sanjayStatus = results[1];
      _panoptikonStatus = results[2];
      notifyListeners();
    } catch (e) {
      _error = 'Defense & Reliability refresh failed: $e';
      notifyListeners();
    }
  }

  Future<void> refreshPanoptikon() async {
    try {
      final results = await Future.wait<Map<String, dynamic>>([
        repository.loadPanoptikonScan(),
        repository.loadPanoptikonPins(),
        repository.loadPanoptikonLedger(),
      ]);
      _panoptikonScan = results[0];
      _panoptikonPins = results[1];
      _panoptikonLedger = results[2];
      notifyListeners();
    } catch (e) {
      _error = 'Panoptikon refresh failed: $e';
      notifyListeners();
    }
  }

  Future<void> pinInvariantFile(String relPath) async {
    final clean = relPath.trim();
    if (clean.isEmpty) return;
    try {
      _panoptikonPins = await repository.pinPanoptikonFile(clean);
      notifyListeners();
    } catch (e) {
      _error = 'Pin failed: $e';
      notifyListeners();
    }
  }

  Future<void> inspectPatchTx(String txId) async {
    try {
      _inspectedTx = await repository.inspectPatchTransaction(txId);
      notifyListeners();
    } catch (e) {
      _error = 'Inspect tx failed: $e';
      notifyListeners();
    }
  }
}
