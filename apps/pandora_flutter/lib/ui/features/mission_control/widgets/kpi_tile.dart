// Copyright (c) 2026 AGENT-PANDORA Contributors
// Licensed under GPL-3.0-or-later

import 'package:flutter/widget_previews.dart';
import 'package:material_ui/material_ui.dart';

/// Exponential deceleration curve from oil-motion-effect (`cubic-bezier(0.22, 1, 0.36, 1)`).
const Curve pandoraDecelCurve = Cubic(0.22, 1.0, 0.36, 1.0);

class KpiTile extends StatelessWidget {
  const KpiTile({
    super.key,
    required this.title,
    required this.value,
    this.accentColor,
  });

  final String title;
  final String value;
  final Color? accentColor;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final reducedMotion = MediaQuery.disableAnimationsOf(context);
    final accent = accentColor ?? theme.colorScheme.primary;

    return TweenAnimationBuilder<double>(
      tween: Tween(begin: reducedMotion ? 1.0 : 0.97, end: 1.0),
      duration: reducedMotion
          ? const Duration(milliseconds: 140)
          : const Duration(milliseconds: 280),
      curve: pandoraDecelCurve,
      builder: (context, scale, child) =>
          Transform.scale(scale: scale, child: child),
      child: Container(
        padding: const EdgeInsets.symmetric(horizontal: 18, vertical: 14),
        decoration: BoxDecoration(
          color: theme.colorScheme.surfaceContainerHigh.withValues(alpha: 0.85),
          borderRadius: BorderRadius.circular(14),
          border: Border.all(
            color: theme.colorScheme.outlineVariant.withValues(alpha: 0.45),
          ),
        ),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          mainAxisSize: MainAxisSize.min,
          children: [
            Row(
              mainAxisSize: MainAxisSize.min,
              children: [
                Container(
                  width: 7,
                  height: 7,
                  decoration: BoxDecoration(
                    color: accent,
                    shape: BoxShape.circle,
                  ),
                ),
                const SizedBox(width: 6),
                Text(
                  title,
                  style: theme.textTheme.labelMedium?.copyWith(
                    color: theme.colorScheme.onSurfaceVariant,
                    letterSpacing: 0.3,
                  ),
                ),
              ],
            ),
            const SizedBox(height: 6),
            Text(
              value,
              style: theme.textTheme.headlineSmall?.copyWith(
                fontWeight: FontWeight.w700,
                fontFeatures: const [FontFeature.tabularFigures()],
              ),
            ),
          ],
        ),
      ),
    );
  }
}

@Preview(
  name: 'KPI Tile - Dark',
  group: 'Cockpit',
  brightness: Brightness.dark,
)
Widget kpiTileDarkPreview() => const MaterialApp(
  home: Scaffold(
    body: Center(
      child: KpiTile(
        title: 'JEPA Surprise',
        value: '0.425',
        accentColor: Color(0xFF38BDF8),
      ),
    ),
  ),
);

@Preview(
  name: 'KPI Tile - Light',
  group: 'Cockpit',
  brightness: Brightness.light,
)
Widget kpiTileLightPreview() => const MaterialApp(
  home: Scaffold(
    body: Center(
      child: KpiTile(
        title: 'Panels',
        value: '12/12',
        accentColor: Color(0xFF34D399),
      ),
    ),
  ),
);
