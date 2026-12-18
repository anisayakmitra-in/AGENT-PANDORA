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
