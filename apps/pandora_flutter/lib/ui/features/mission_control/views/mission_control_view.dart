// Copyright (c) 2026 AGENT-PANDORA Contributors
// Licensed under GPL-3.0-or-later

import 'package:go_router/go_router.dart';
import 'package:material_ui/material_ui.dart';

import '../../../../domain/models/cockpit_models.dart';
import '../../../../l10n/app_localizations.dart';
import '../view_models/mission_control_vm.dart';
import '../widgets/kpi_tile.dart';

class MissionControlShellView extends StatelessWidget {
  const MissionControlShellView({
    super.key,
    required this.navigationShell,
    required this.viewModel,
  });

  final StatefulNavigationShell navigationShell;
  final MissionControlViewModel viewModel;

  @override
  Widget build(BuildContext context) {
    final l10n = AppLocalizations.of(context)!;
    final destinations = [
      NavigationDestination(
        icon: const Icon(Icons.dashboard_outlined),
        selectedIcon: const Icon(Icons.dashboard),
        label: l10n.navOverview,
      ),
      NavigationDestination(
        icon: const Icon(Icons.psychology_outlined),
        selectedIcon: const Icon(Icons.psychology),
        label: l10n.navJepa,
      ),
      NavigationDestination(
        icon: const Icon(Icons.factory_outlined),
        selectedIcon: const Icon(Icons.factory),
        label: l10n.navFactory,
      ),
      NavigationDestination(
        icon: const Icon(Icons.privacy_tip_outlined),
        selectedIcon: const Icon(Icons.privacy_tip),
        label: l10n.navPrivacy,
      ),
    ];

    return LayoutBuilder(
      builder: (context, constraints) {
        final useRail = constraints.maxWidth >= 840;
        return Scaffold(
          appBar: AppBar(
            title: Text(l10n.appTitle),
            actions: [
              IconButton(
                key: const ValueKey('refresh_button'),
                tooltip: l10n.refreshTooltip,
                onPressed: viewModel.loading ? null : viewModel.refresh,
                icon: const Icon(Icons.refresh),
              ),
            ],
          ),
          body: Row(
            children: [
              if (useRail)
                NavigationRail(
                  selectedIndex: navigationShell.currentIndex,
                  onDestinationSelected: (idx) => navigationShell.goBranch(
                    idx,
                    initialLocation: idx == navigationShell.currentIndex,
                  ),
                  labelType: NavigationRailLabelType.all,
                  destinations: destinations
                      .map(
                        (d) => NavigationRailDestination(
                          icon: d.icon,
                          selectedIcon: d.selectedIcon,
                          label: Text(d.label),
                        ),
                      )
                      .toList(),
                ),
              Expanded(child: navigationShell),
            ],
          ),
          bottomNavigationBar: useRail
              ? null
              : NavigationBar(
                  selectedIndex: navigationShell.currentIndex,
                  onDestinationSelected: (idx) => navigationShell.goBranch(
                    idx,
                    initialLocation: idx == navigationShell.currentIndex,
                  ),
                  destinations: destinations,
                ),
        );
      },
    );
  }
}

class MissionControlBranchBody extends StatelessWidget {
  const MissionControlBranchBody({
    super.key,
    required this.branchIndex,
    required this.viewModel,
  });

  final int branchIndex;
  final MissionControlViewModel viewModel;

  @override
  Widget build(BuildContext context) {
    final reducedMotion = MediaQuery.disableAnimationsOf(context);

    return ListenableBuilder(
      listenable: viewModel,
      builder: (context, _) {
        final telemetry = viewModel.telemetry;
        final child = switch (branchIndex) {
          3 => _PrivacyTab(viewModel: viewModel),
          _ => _TelemetryTab(
              branchIndex: branchIndex,
              telemetry: telemetry,
              loading: viewModel.loading,
              error: viewModel.error,
              onRetry: viewModel.refresh,
            ),
        };

        return AnimatedSwitcher(
          duration: Duration(milliseconds: reducedMotion ? 140 : 240),
          switchInCurve: pandoraDecelCurve,
          child: KeyedSubtree(
            key: ValueKey('branch_$branchIndex'),
            child: child,
          ),
        );
      },
    );
  }
}

class _TelemetryTab extends StatelessWidget {
  const _TelemetryTab({
    required this.branchIndex,
    required this.telemetry,
    required this.loading,
    required this.error,
    required this.onRetry,
  });

  final int branchIndex;
  final CockpitTelemetry? telemetry;
  final bool loading;
  final String? error;
  final VoidCallback onRetry;

  @override
  Widget build(BuildContext context) {
    final l10n = AppLocalizations.of(context)!;
    final theme = Theme.of(context);
    final panels = telemetry?.panels ?? const <CockpitPanel>[];

    return ListView(
      padding: const EdgeInsets.all(20),
      children: [
        if (loading) const LinearProgressIndicator(),
        if (error != null)
          Card(
            color: theme.colorScheme.errorContainer,
            child: ListTile(
              title: Text(l10n.offlineBanner),
              subtitle: Text(error!),
              trailing: FilledButton(
                onPressed: onRetry,
                child: Text(l10n.retryAction),
              ),
            ),
          ),
        Wrap(
          spacing: 12,
          runSpacing: 12,
          children: [
            KpiTile(
              key: const ValueKey('kpi_panels'),
              title: l10n.kpiPanelsTitle,
              value:
                  '${telemetry?.healthyPanels ?? 0}/${telemetry?.panelCount ?? 0}',
              accentColor: const Color(0xFF34D399),
            ),
            KpiTile(
              key: const ValueKey('kpi_jepa_surprise'),
              title: l10n.kpiJepaSurpriseTitle,
              value: (telemetry?.jepaSurprise ?? 0).toStringAsFixed(3),
              accentColor: const Color(0xFF38BDF8),
            ),
            KpiTile(
              key: const ValueKey('kpi_vicreg_loss'),
              title: l10n.kpiVicregLossTitle,
              value: (telemetry?.jepaVicregLoss ?? 0).toStringAsFixed(4),
              accentColor: const Color(0xFFA78BFA),
            ),
          ],
        ),
        const SizedBox(height: 20),
        ...panels
            .where((p) => branchIndex != 1 || p.kind.contains('Jepa'))
            .map(
              (panel) => Card(
                margin: const EdgeInsets.only(bottom: 10),
                child: ListTile(
                  title: Text(panel.title),
                  subtitle: Text(panel.kind),
                  trailing: Chip(label: Text(panel.health)),
                  onTap: () => context.push('/panel/${panel.kind}'),
                ),
              ),
            ),
      ],
    );
  }
}

class _PrivacyTab extends StatelessWidget {
  const _PrivacyTab({required this.viewModel});

  final MissionControlViewModel viewModel;

  Future<void> _confirmAndPurge(BuildContext context) async {
    final l10n = AppLocalizations.of(context)!;
    final confirmed = await showDialog<bool>(
      context: context,
      builder: (ctx) => AlertDialog(
        title: Text(l10n.purgeConfirmTitle),
        content: Text(l10n.purgeConfirmBody),
        actions: [
          TextButton(
            onPressed: () => Navigator.of(ctx).pop(false),
            child: Text(l10n.purgeCancel),
          ),
          FilledButton(
            key: const ValueKey('confirm_purge_button'),
            onPressed: () => Navigator.of(ctx).pop(true),
            child: Text(l10n.purgeConfirmAction),
          ),
        ],
      ),
    );
    if (confirmed == true) {
      viewModel.markLocalDataPurged();
    }
  }

  @override
  Widget build(BuildContext context) {
    final l10n = AppLocalizations.of(context)!;
    return Padding(
      padding: const EdgeInsets.all(20),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Text(
            l10n.purgeTitle,
            style: Theme.of(context).textTheme.headlineSmall,
          ),
          const SizedBox(height: 12),
          Text(l10n.purgeDescription),
          const SizedBox(height: 20),
          FilledButton.tonalIcon(
            key: const ValueKey('purge_button'),
            onPressed: () => _confirmAndPurge(context),
            icon: const Icon(Icons.delete_sweep_outlined),
            label: Text(l10n.purgeButton),
          ),
          if (viewModel.localDataPurged) ...[
            const SizedBox(height: 16),
            Text(
              l10n.purgedNotice,
              key: const ValueKey('purged_notice'),
              style: TextStyle(color: Theme.of(context).colorScheme.primary),
            ),
          ],
        ],
      ),
    );
  }
}

class PanelDetailView extends StatelessWidget {
  const PanelDetailView({super.key, required this.panelKind});

  final String panelKind;

  @override
  Widget build(BuildContext context) {
    final l10n = AppLocalizations.of(context)!;
    return Scaffold(
      appBar: AppBar(title: Text(l10n.panelDetailTitle)),
      body: Center(
        child: Text(
          panelKind,
          style: Theme.of(context).textTheme.headlineMedium,
        ),
      ),
    );
  }
}
