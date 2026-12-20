// Copyright (c) 2026 AGENT-PANDORA Contributors
// Licensed under GPL-3.0-or-later

import 'dart:ffi';
import 'dart:io';

typedef _SurpriseNative = Double Function(Double, Double);
typedef _SurpriseDart = double Function(double, double);
typedef _HealthNative = Double Function(Uint32, Uint32);
typedef _HealthDart = double Function(int, int);

final DynamicLibrary? _lib = _tryOpenLibrary();

DynamicLibrary? _tryOpenLibrary() {
  try {
    if (Platform.isWindows) return DynamicLibrary.open('pandora_ffi.dll');
    if (Platform.isMacOS) return DynamicLibrary.open('libpandora_ffi.dylib');
    return DynamicLibrary.open('libpandora_ffi.so');
  } catch (_) {
    return null;
  }
}

final _SurpriseDart? _nativeSurprise = _lib
    ?.lookupFunction<_SurpriseNative, _SurpriseDart>(
      'pandora_jepa_surprise_z',
      isLeaf: true,
    );

final _HealthDart? _nativeHealth = _lib
    ?.lookupFunction<_HealthNative, _HealthDart>(
      'pandora_cockpit_health_score',
      isLeaf: true,
    );

double pandoraJepaSurpriseZ(double predictionError, double baselineStd) {
  final fn = _nativeSurprise;
  if (fn != null) return fn(predictionError, baselineStd);
  if (baselineStd <= 1e-9) return 0.0;
  return predictionError.abs() / baselineStd;
}

double pandoraCockpitHealthScore(int healthyPanels, int totalPanels) {
  final fn = _nativeHealth;
  if (fn != null) return fn(healthyPanels, totalPanels);
  if (totalPanels <= 0) return 0.0;
  final ratio = (healthyPanels / totalPanels).clamp(0.0, 1.0);
  return ratio * 100.0;
}
