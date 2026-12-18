// Copyright (c) 2026 AGENT-PANDORA Contributors
// Licensed under GPL-3.0-or-later

import 'package:flutter/widgets.dart';

import '../../../../data/repositories/cockpit_repository.dart';
import '../../../../domain/models/cockpit_models.dart';

class MissionControlViewModel extends ChangeNotifier {
  MissionControlViewModel({required this.repository, Locale? initialLocale})
    : _locale = initialLocale;

  final CockpitRepository repository;

  CockpitTelemetry? _telemetry;
  bool _loading = false;
  String? _error;
  bool _localDataPurged = false;
  String _searchQuery = '';
  bool _onlyHealthy = false;
  Locale? _locale;

  CockpitTelemetry? get telemetry => _telemetry;
  bool get loading => _loading;
  String? get error => _error;
  bool get localDataPurged => _localDataPurged;
  String get searchQuery => _searchQuery;
  bool get onlyHealthy => _onlyHealthy;
  Locale? get locale => _locale;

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
    notifyListeners();
  }

  Future<void> refresh() async {
    _loading = true;
    _error = null;
    _localDataPurged = false;
    notifyListeners();
    try {
      _telemetry = await repository.loadTelemetry();
    } catch (e) {
      _error = e.toString();
    } finally {
      _loading = false;
      notifyListeners();
    }
  }

  void markLocalDataPurged() {
    _telemetry = null;
    _localDataPurged = true;
    notifyListeners();
  }
}
