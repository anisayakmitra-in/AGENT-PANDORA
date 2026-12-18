// Copyright (c) 2026 AGENT-PANDORA Contributors
// Licensed under GPL-3.0-or-later

import 'package:go_router/go_router.dart';
import 'package:material_ui/material_ui.dart';

import '../../../../domain/models/cockpit_models.dart';
import '../../../../l10n/app_localizations.dart';
import '../view_models/mission_control_vm.dart';
import '../widgets/glass_panel_card.dart';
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
            title: Row(
              children: [
                Flexible(
                  child: Text(
                    l10n.appTitle,
                    overflow: TextOverflow.ellipsis,
                  ),
                ),
                if (constraints.maxWidth >= 600) ...[
                  const SizedBox(width: 12),
                  ListenableBuilder(
                    listenable: viewModel,
                    builder: (context, _) {
                      final online = viewModel.error == null;
                      return Container(
                        padding: const EdgeInsets.symmetric(
                          horizontal: 10,
                          vertical: 4,
                        ),
                        decoration: BoxDecoration(
                          color: (online
                                  ? const Color(0xFF34D399)
                                  : Theme.of(context).colorScheme.error)
                              .withValues(alpha: 0.14),
                          borderRadius: BorderRadius.circular(999),
                        ),
                        child: Text(
                          '127.0.0.1:47120',
                          style: Theme.of(context).textTheme.labelSmall,
                        ),
                      );
                    },
                  ),
                ],
              ],
            ),
            actions: [
              TextButton.icon(
                key: const ValueKey('locale_toggle'),
                onPressed: viewModel.toggleLocale,
                icon: const Icon(Icons.translate, size: 18),
                label: Text(
                  Localizations.localeOf(context).languageCode == 'bn'
                      ? 'EN'
                      : 'বাংলা',
                ),
              ),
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
        final child = switch (branchIndex) {
          1 => _JepaTab(viewModel: viewModel),
          2 => _FactoryTab(viewModel: viewModel),
          3 => _PrivacyTab(viewModel: viewModel),
          _ => _OverviewTab(viewModel: viewModel),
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

class _OverviewTab extends StatelessWidget {
  const _OverviewTab({required this.viewModel});

  final MissionControlViewModel viewModel;

  @override
  Widget build(BuildContext context) {
    final l10n = AppLocalizations.of(context)!;
    final theme = Theme.of(context);
    final telemetry = viewModel.telemetry;
    final panels = viewModel.filteredPanels();

    return ListView(
      padding: const EdgeInsets.all(20),
      children: [
        if (viewModel.loading) const LinearProgressIndicator(),
        if (viewModel.error != null)
          Card(
            color: theme.colorScheme.errorContainer,
            child: ListTile(
              title: Text(l10n.offlineBanner),
              subtitle: Text(viewModel.error!),
              trailing: FilledButton(
                onPressed: viewModel.refresh,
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
            KpiTile(
              key: const ValueKey('kpi_containment'),
              title: l10n.kpiContainmentTitle,
              value: l10n.kpiContainmentValue,
              accentColor: const Color(0xFF2DD4BF),
            ),
          ],
        ),
        const SizedBox(height: 20),
        Wrap(
          spacing: 10,
          runSpacing: 10,
          crossAxisAlignment: WrapCrossAlignment.center,
          children: [
            SizedBox(
              width: 280,
              child: TextField(
                key: const ValueKey('panel_search_field'),
                onChanged: viewModel.setSearchQuery,
                decoration: InputDecoration(
                  hintText: l10n.searchPanelsHint,
                  prefixIcon: const Icon(Icons.search),
                  isDense: true,
                  border: OutlineInputBorder(
                    borderRadius: BorderRadius.circular(14),
                  ),
                ),
              ),
            ),
            ChoiceChip(
              label: Text(l10n.filterAll),
              selected: !viewModel.onlyHealthy,
              onSelected: (_) => viewModel.setOnlyHealthy(false),
            ),
            ChoiceChip(
              label: Text(l10n.filterHealthy),
              selected: viewModel.onlyHealthy,
              onSelected: (_) => viewModel.setOnlyHealthy(true),
            ),
          ],
        ),
        const SizedBox(height: 16),
        if (panels.isEmpty)
          Padding(
            padding: const EdgeInsets.symmetric(vertical: 24),
            child: Text(l10n.noPanelsMatch),
          )
        else
          _ResponsivePanelGrid(panels: panels),
      ],
    );
  }
}

class _ResponsivePanelGrid extends StatelessWidget {
  const _ResponsivePanelGrid({required this.panels});

  final List<CockpitPanel> panels;

  @override
  Widget build(BuildContext context) {
    return LayoutBuilder(
      builder: (context, constraints) {
        final columns = constraints.maxWidth >= 1024
            ? 3
            : constraints.maxWidth >= 600
                ? 2
                : 1;
        final spacing = 12.0;
        final cardWidth =
            (constraints.maxWidth - spacing * (columns - 1)) / columns;

        return Wrap(
          spacing: spacing,
          runSpacing: spacing,
          children: panels
              .map(
                (panel) => SizedBox(
                  width: cardWidth,
                  child: GlassPanelCard(
                    panel: panel,
                    onTap: () => context.push('/panel/${panel.kind}'),
                  ),
                ),
              )
              .toList(),
        );
      },
    );
  }
}

class _JepaTab extends StatelessWidget {
  const _JepaTab({required this.viewModel});

  final MissionControlViewModel viewModel;

  @override
  Widget build(BuildContext context) {
    final l10n = AppLocalizations.of(context)!;
    final theme = Theme.of(context);
    final telemetry = viewModel.telemetry;
    final surprise = (telemetry?.jepaSurprise ?? 0).clamp(0.0, 2.0) / 2.0;
    final vicreg = (telemetry?.jepaVicregLoss ?? 0).clamp(0.0, 1.0);
    final jepaPanels = viewModel.filteredPanels(jepaOnly: true);

    return ListView(
      padding: const EdgeInsets.all(20),
      children: [
        Text(l10n.jepaSectionTitle, style: theme.textTheme.headlineSmall),
        const SizedBox(height: 6),
        Text(
          l10n.jepaSectionSubtitle,
          style: theme.textTheme.bodyMedium?.copyWith(
            color: theme.colorScheme.onSurfaceVariant,
          ),
        ),
        const SizedBox(height: 16),
        Card(
          child: Padding(
            padding: const EdgeInsets.all(16),
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Text(
                  '${l10n.kpiJepaSurpriseTitle}: ${(telemetry?.jepaSurprise ?? 0).toStringAsFixed(3)}',
                ),
                const SizedBox(height: 8),
                LinearProgressIndicator(value: surprise, minHeight: 8),
                const SizedBox(height: 16),
                Text(
                  '${l10n.kpiVicregLossTitle}: ${(telemetry?.jepaVicregLoss ?? 0).toStringAsFixed(4)}',
                ),
                const SizedBox(height: 8),
                LinearProgressIndicator(value: vicreg, minHeight: 8),
              ],
            ),
          ),
        ),
        const SizedBox(height: 16),
        _ResponsivePanelGrid(panels: jepaPanels),
      ],
    );
  }
}

class _FactoryTab extends StatelessWidget {
  const _FactoryTab({required this.viewModel});

  final MissionControlViewModel viewModel;

  @override
  Widget build(BuildContext context) {
    final l10n = AppLocalizations.of(context)!;
    final theme = Theme.of(context);
    final stages = [
      (l10n.factoryStageSpec, Icons.architecture_outlined),
      (l10n.factoryStageBuild, Icons.build_circle_outlined),
      (l10n.factoryStageVerify, Icons.verified_outlined),
    ];

    return ListView(
      padding: const EdgeInsets.all(20),
      children: [
        Text(l10n.factorySectionTitle, style: theme.textTheme.headlineSmall),
        const SizedBox(height: 6),
        Text(
          l10n.factorySectionSubtitle,
          style: theme.textTheme.bodyMedium?.copyWith(
            color: theme.colorScheme.onSurfaceVariant,
          ),
        ),
        const SizedBox(height: 16),
        ...stages.map(
          (stage) => Card(
            margin: const EdgeInsets.only(bottom: 10),
            child: ListTile(
              leading: Icon(stage.$2, color: const Color(0xFF38BDF8)),
              title: Text(stage.$1),
              trailing: const Icon(Icons.check_circle, color: Color(0xFF34D399)),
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
    final theme = Theme.of(context);
    return ListView(
      padding: const EdgeInsets.all(20),
      children: [
        Card(
          child: Padding(
            padding: const EdgeInsets.all(18),
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Text(l10n.purgeTitle, style: theme.textTheme.titleLarge),
                const SizedBox(height: 10),
                Text(l10n.purgeDescription),
                const SizedBox(height: 16),
                FilledButton.tonalIcon(
                  key: const ValueKey('purge_button'),
                  onPressed: () => _confirmAndPurge(context),
                  icon: const Icon(Icons.delete_sweep_outlined),
                  label: Text(l10n.purgeButton),
                ),
                if (viewModel.localDataPurged) ...[
                  const SizedBox(height: 12),
                  Text(
                    l10n.purgedNotice,
                    key: const ValueKey('purged_notice'),
                    style: TextStyle(color: theme.colorScheme.primary),
                  ),
                ],
              ],
            ),
          ),
        ),
        const SizedBox(height: 12),
        Card(
          child: ListTile(
            leading: const Icon(Icons.gavel_outlined),
            title: Text(l10n.legalSectionTitle),
            subtitle: Text(l10n.legalSectionBody),
          ),
        ),
      ],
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
        child: Card(
          margin: const EdgeInsets.all(24),
          child: Padding(
            padding: const EdgeInsets.all(24),
            child: Column(
              mainAxisSize: MainAxisSize.min,
              children: [
                const Icon(Icons.widgets_outlined, size: 40),
                const SizedBox(height: 12),
                Text(
                  panelKind,
                  style: Theme.of(context).textTheme.headlineSmall,
                ),
              ],
            ),
          ),
        ),
      ),
    );
  }
}
