// Copyright (c) 2026 AGENT-PANDORA Contributors
// Licensed under GPL-3.0-or-later

import 'package:flutter/widget_previews.dart';
import 'package:material_ui/material_ui.dart';

import '../../../../domain/models/cockpit_models.dart';

class GlassPanelCard extends StatelessWidget {
  const GlassPanelCard({
    super.key,
    required this.panel,
    required this.onTap,
  });

  final CockpitPanel panel;
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final isHealthy = panel.health.toLowerCase() == 'healthy';
    final statusColor = isHealthy
        ? const Color(0xFF34D399)
        : theme.colorScheme.tertiary;

    return Material(
      color: theme.colorScheme.surfaceContainerHigh.withValues(alpha: 0.68),
      borderRadius: BorderRadius.circular(18),
      child: InkWell(
        onTap: onTap,
        borderRadius: BorderRadius.circular(18),
        child: Container(
          padding: const EdgeInsets.all(16),
          decoration: BoxDecoration(
            borderRadius: BorderRadius.circular(18),
            border: Border.all(
              color: theme.colorScheme.outlineVariant.withValues(alpha: 0.35),
            ),
          ),
          child: Row(
            children: [
              Container(
                width: 10,
                height: 10,
                decoration: BoxDecoration(
                  color: statusColor,
                  shape: BoxShape.circle,
                ),
              ),
              const SizedBox(width: 12),
              Expanded(
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  mainAxisSize: MainAxisSize.min,
                  children: [
                    Text(
                      panel.title,
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                      style: theme.textTheme.titleSmall?.copyWith(
                        fontWeight: FontWeight.w600,
                      ),
                    ),
                    const SizedBox(height: 2),
                    Text(
                      panel.kind,
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                      style: theme.textTheme.bodySmall?.copyWith(
                        color: theme.colorScheme.onSurfaceVariant,
                      ),
                    ),
                  ],
                ),
              ),
              const SizedBox(width: 8),
              Chip(
                label: Text(panel.health),
                visualDensity: VisualDensity.compact,
                side: BorderSide(color: statusColor.withValues(alpha: 0.4)),
              ),
              const SizedBox(width: 4),
              Icon(
                Icons.chevron_right,
                size: 18,
                color: theme.colorScheme.onSurfaceVariant,
              ),
            ],
          ),
        ),
      ),
    );
  }
}

@Preview(name: 'Glass Panel Card', group: 'Cockpit', brightness: Brightness.dark)
Widget glassPanelCardPreview() => MaterialApp(
  home: Scaffold(
    body: Center(
      child: SizedBox(
        width: 360,
        child: GlassPanelCard(
          panel: const CockpitPanel(
            kind: 'JepaWorldModel',
            title: 'JEPA World Model',
            health: 'Healthy',
          ),
          onTap: () {},
        ),
      ),
    ),
  ),
);
