// Copyright (c) 2026 AGENT-PANDORA Contributors
// Licensed under GPL-3.0-or-later

double pandoraJepaSurpriseZ(double predictionError, double baselineStd) {
  if (baselineStd <= 1e-9) return 0.0;
  return predictionError.abs() / baselineStd;
}

double pandoraCockpitHealthScore(int healthyPanels, int totalPanels) {
  if (totalPanels <= 0) return 0.0;
  final ratio = (healthyPanels / totalPanels).clamp(0.0, 1.0);
  return ratio * 100.0;
}
