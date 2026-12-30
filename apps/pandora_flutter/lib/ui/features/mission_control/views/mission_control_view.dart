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
        icon: const Icon(Icons.chat_bubble_outline),
        selectedIcon: const Icon(Icons.chat_bubble),
        label: l10n.navChat,
      ),
      NavigationDestination(
        icon: const Icon(Icons.folder_outlined),
        selectedIcon: const Icon(Icons.folder),
        label: l10n.navWorkspace,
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

    // Mobile NavigationBar keeps <= 5 primary destinations.
    const mobileBranchIndices = [0, 1, 2, 4, 5];
    final mobileSelectedIdx = mobileBranchIndices.indexOf(
      navigationShell.currentIndex,
    );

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
              ListenableBuilder(
                listenable: viewModel,
                builder: (context, _) {
                  final isDark = viewModel.themeMode == ThemeMode.dark;
                  return IconButton(
                    key: const ValueKey('theme_toggle'),
                    tooltip: isDark ? 'Switch to Light theme' : 'Switch to Dark theme',
                    onPressed: viewModel.toggleThemeMode,
                    icon: Icon(
                      isDark ? Icons.light_mode_outlined : Icons.dark_mode_outlined,
                    ),
                  );
                },
              ),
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
              ListenableBuilder(
                listenable: viewModel,
                builder: (context, _) {
                  return IconButton(
                    key: const ValueKey('refresh_button'),
                    tooltip: l10n.refreshTooltip,
                    onPressed: viewModel.loading ? null : viewModel.refresh,
                    icon: const Icon(Icons.refresh),
                  );
                },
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
                  selectedIndex: mobileSelectedIdx < 0 ? 0 : mobileSelectedIdx,
                  onDestinationSelected: (pos) {
                    final branchIdx = mobileBranchIndices[pos];
                    navigationShell.goBranch(
                      branchIdx,
                      initialLocation: branchIdx == navigationShell.currentIndex,
                    );
                  },
                  destinations: mobileBranchIndices
                      .map((idx) => destinations[idx])
                      .toList(),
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
          1 => _ChatTab(viewModel: viewModel),
          2 => _WorkspaceTab(viewModel: viewModel),
          3 => _JepaTab(viewModel: viewModel),
          4 => _FactoryTab(viewModel: viewModel),
          5 => _PrivacyTab(viewModel: viewModel),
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
              accentColor: const Color(0xFFF59E0B),
            ),
            KpiTile(
              key: const ValueKey('kpi_containment'),
              title: l10n.kpiContainmentTitle,
              value: '${viewModel.healthScorePercent.toStringAsFixed(0)}%',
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
        const SizedBox(height: 16),
        _DotsAndPluginsSection(viewModel: viewModel),
      ],
    );
  }
}

class _DotsAndPluginsSection extends StatefulWidget {
  const _DotsAndPluginsSection({required this.viewModel});

  final MissionControlViewModel viewModel;

  @override
  State<_DotsAndPluginsSection> createState() => _DotsAndPluginsSectionState();
}

class _DotsAndPluginsSectionState extends State<_DotsAndPluginsSection> {
  final _nameCtrl = TextEditingController();
  final _goalCtrl = TextEditingController();
  final _urlCtrl = TextEditingController();
  String? _nameError;
  String? _goalError;
  String? _urlError;

  @override
  void dispose() {
    _nameCtrl.dispose();
    _goalCtrl.dispose();
    _urlCtrl.dispose();
    super.dispose();
  }

  void _showUndoSnackBar(String message, VoidCallback onUndo) {
    final messenger = ScaffoldMessenger.maybeOf(context);
    if (messenger == null) return;
    messenger
      ..hideCurrentSnackBar()
      ..showSnackBar(
        SnackBar(
          content: Text(message),
          action: SnackBarAction(
            label: 'Undo',
            onPressed: onUndo,
          ),
        ),
      );
  }

  Future<void> _showRedirectDialog(BuildContext context, String dotId) async {
    final ctrl = TextEditingController();
    final instruction = await showDialog<String>(
      context: context,
      builder: (ctx) => AlertDialog(
        title: Text('Redirect $dotId'),
        content: TextField(
          controller: ctrl,
          autofocus: true,
          decoration: const InputDecoration(hintText: 'New instruction'),
        ),
        actions: [
          TextButton(
            onPressed: () => Navigator.of(ctx).pop(),
            child: const Text('Cancel'),
          ),
          FilledButton(
            onPressed: () => Navigator.of(ctx).pop(ctrl.text.trim()),
            child: const Text('Send'),
          ),
        ],
      ),
    );
    ctrl.dispose();
    if (instruction != null && instruction.isNotEmpty) {
      await widget.viewModel.redirectDot(dotId, instruction);
    }
  }

  @override
  Widget build(BuildContext context) {
    final vm = widget.viewModel;
    final theme = Theme.of(context);
    final dots = vm.dots;
    final packs = vm.verticalPacks;
    final enabledPacks = packs.where((p) => p['enabled'] == true).length;
    final browser = vm.browserStatus;
    final torPort = browser?['tor_socks_port'] ?? 9050;
    final geckoBin = browser?['gecko_binary'];
    final feedback = vm.dotsFeedback;
    final urlResult = vm.browserCheckResult;

    return Card(
      child: Padding(
        padding: const EdgeInsets.all(16),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Row(
              mainAxisAlignment: MainAxisAlignment.spaceBetween,
              children: [
                Expanded(
                  child: Text(
                    'Always-On Dots & Vertical Plugins',
                    style: theme.textTheme.titleMedium,
                    overflow: TextOverflow.ellipsis,
                  ),
                ),
                TextButton.icon(
                  onPressed: vm.refreshDotsAndPlugins,
                  icon: const Icon(Icons.sync, size: 18),
                  label: const Text('Sync'),
                ),
              ],
            ),
            const SizedBox(height: 6),
            Text(
              'Dots: ${dots.length} · Vertical Packs: $enabledPacks/${packs.length} on · Gecko Tor: ${geckoBin != null ? 'READY' : 'SOCKS5 :$torPort'}',
              style: theme.textTheme.bodySmall,
            ),
            const SizedBox(height: 12),
            Wrap(
              spacing: 8,
              runSpacing: 8,
              crossAxisAlignment: WrapCrossAlignment.start,
              children: [
                SizedBox(
                  width: 140,
                  child: TextField(
                    key: const ValueKey('dot_name_input'),
                    controller: _nameCtrl,
                    onChanged: (_) {
                      if (_nameError != null) {
                        setState(() => _nameError = null);
                      }
                    },
                    decoration: InputDecoration(
                      isDense: true,
                      labelText: 'Dot name',
                      errorText: _nameError,
                      border: const OutlineInputBorder(),
                    ),
                  ),
                ),
                SizedBox(
                  width: 220,
                  child: TextField(
                    key: const ValueKey('dot_goal_input'),
                    controller: _goalCtrl,
                    onChanged: (_) {
                      if (_goalError != null) {
                        setState(() => _goalError = null);
                      }
                    },
                    decoration: InputDecoration(
                      isDense: true,
                      labelText: 'Goal / task',
                      errorText: _goalError,
                      border: const OutlineInputBorder(),
                    ),
                  ),
                ),
                FilledButton.icon(
                  key: const ValueKey('dot_spawn_button'),
                  onPressed: () async {
                    final n = _nameCtrl.text.trim();
                    final g = _goalCtrl.text.trim();
                    if (n.length < 2) {
                      setState(() {
                        _nameError = 'Dot name must be at least 2 characters.';
                      });
                      return;
                    }
                    if (g.length < 3) {
                      setState(() {
                        _goalError = 'Dot goal must be at least 3 characters.';
                      });
                      return;
                    }
                    setState(() {
                      _nameError = null;
                      _goalError = null;
                    });
                    await vm.spawnDot(n, g);
                    if (!vm.dotsFeedbackIsError) {
                      _nameCtrl.clear();
                      _goalCtrl.clear();
                    }
                  },
                  icon: const Icon(Icons.add, size: 18),
                  label: const Text('Spawn'),
                ),
              ],
            ),
            if (feedback != null && feedback.isNotEmpty) ...[
              const SizedBox(height: 8),
              Wrap(
                spacing: 8,
                runSpacing: 6,
                crossAxisAlignment: WrapCrossAlignment.center,
                children: [
                  Text(
                    feedback,
                    style: theme.textTheme.bodySmall?.copyWith(
                      color: vm.dotsFeedbackIsError
                          ? theme.colorScheme.error
                          : const Color(0xFF10B981),
                    ),
                  ),
                  if (vm.dotsFeedbackIsError && dots.isEmpty)
                    OutlinedButton.icon(
                      onPressed: vm.refreshDotsAndPlugins,
                      icon: const Icon(Icons.refresh, size: 16),
                      label: const Text('Retry'),
                    ),
                ],
              ),
            ],
            if (dots.isNotEmpty) ...[
              const SizedBox(height: 12),
              for (final d in dots.take(6)) ...[
                Builder(
                  builder: (context) {
                    final dotId = (d['dot_id'] ?? '').toString();
                    final pendingTakeover = d['pending_takeover'] != null;
                    final steps = (d['flight_log'] as List<dynamic>?)?.length ?? 0;
                    return Container(
                      width: double.infinity,
                      margin: const EdgeInsets.only(bottom: 8),
                      padding: const EdgeInsets.all(10),
                      decoration: BoxDecoration(
                        border: Border.all(
                          color: pendingTakeover
                              ? const Color(0xFFF59E0B)
                              : theme.dividerColor,
                        ),
                        borderRadius: BorderRadius.circular(8),
                      ),
                      child: Column(
                        crossAxisAlignment: CrossAxisAlignment.start,
                        children: [
                          Text(
                            '${d['name'] ?? dotId} [${(d['state'] ?? 'unknown').toString().toUpperCase()}]${pendingTakeover ? ' [TAKEOVER]' : ''} · $steps steps',
                            style: theme.textTheme.labelLarge,
                          ),
                          const SizedBox(height: 2),
                          Text(
                            (d['goal'] ?? '').toString(),
                            style: theme.textTheme.bodySmall,
                            overflow: TextOverflow.ellipsis,
                          ),
                          const SizedBox(height: 8),
                          Wrap(
                            spacing: 6,
                            runSpacing: 6,
                            children: [
                              OutlinedButton(
                                onPressed: () async {
                                  await vm.pauseDot(dotId);
                                  if (!vm.dotsFeedbackIsError) {
                                    _showUndoSnackBar(
                                      'Paused $dotId',
                                      () => vm.resumeDot(dotId),
                                    );
                                  }
                                },
                                child: const Text('Pause'),
                              ),
                              OutlinedButton(
                                onPressed: () async {
                                  await vm.resumeDot(dotId);
                                  if (!vm.dotsFeedbackIsError) {
                                    _showUndoSnackBar(
                                      'Resumed $dotId',
                                      () => vm.pauseDot(dotId),
                                    );
                                  }
                                },
                                child: const Text('Resume'),
                              ),
                              OutlinedButton(
                                onPressed: () =>
                                    _showRedirectDialog(context, dotId),
                                child: const Text('Redirect'),
                              ),
                              FilledButton.tonal(
                                onPressed: () => vm.approveDotTakeover(dotId),
                                child: const Text('Approve'),
                              ),
                              TextButton(
                                onPressed: () => vm.verifyDotLog(dotId),
                                child: const Text('Verify Log'),
                              ),
                            ],
                          ),
                        ],
                      ),
                    );
                  },
                ),
              ],
            ],
            if (packs.isNotEmpty) ...[
              const SizedBox(height: 10),
              Text('Vertical Packs', style: theme.textTheme.labelLarge),
              const SizedBox(height: 6),
              Wrap(
                spacing: 8,
                runSpacing: 6,
                children: [
                  for (final p in packs)
                    FilterChip(
                      selected: p['enabled'] == true,
                      label: Text(
                        (p['display_name'] ?? p['pack_id'] ?? '').toString(),
                      ),
                      onSelected: (enabled) async {
                        final packId = (p['pack_id'] ?? '').toString();
                        final label = (p['display_name'] ?? packId).toString();
                        final prev = p['enabled'] == true;
                        await vm.toggleVerticalPlugin(packId, enabled);
                        if (!vm.dotsFeedbackIsError) {
                          _showUndoSnackBar(
                            '$label ${enabled ? 'enabled' : 'disabled'}',
                            () => vm.toggleVerticalPlugin(packId, prev),
                          );
                        }
                      },
                    ),
                ],
              ),
            ],
            const SizedBox(height: 12),
            Wrap(
              spacing: 8,
              runSpacing: 8,
              crossAxisAlignment: WrapCrossAlignment.start,
              children: [
                SizedBox(
                  width: 260,
                  child: TextField(
                    key: const ValueKey('browser_url_input'),
                    controller: _urlCtrl,
                    onChanged: (_) {
                      if (_urlError != null) {
                        setState(() => _urlError = null);
                      }
                    },
                    decoration: InputDecoration(
                      isDense: true,
                      labelText: 'Gecko URL check (clearnet / .onion)',
                      errorText: _urlError,
                      border: const OutlineInputBorder(),
                    ),
                  ),
                ),
                OutlinedButton.icon(
                  key: const ValueKey('browser_check_button'),
                  onPressed: () {
                    final raw = _urlCtrl.text.trim();
                    if (!raw.startsWith('http://') &&
                        !raw.startsWith('https://')) {
                      setState(() {
                        _urlError = 'Enter a valid http:// or https:// URL.';
                      });
                      return;
                    }
                    setState(() => _urlError = null);
                    vm.checkBrowserUrl(raw);
                  },
                  icon: const Icon(Icons.shield_outlined, size: 18),
                  label: const Text('Check URL'),
                ),
              ],
            ),
            if (urlResult != null && urlResult.isNotEmpty) ...[
              const SizedBox(height: 6),
              Text(
                urlResult,
                style: theme.textTheme.bodySmall?.copyWith(
                  color: vm.browserCheckAllowed == true
                      ? const Color(0xFF10B981)
                      : theme.colorScheme.error,
                ),
              ),
            ],
          ],
        ),
      ),
    );
  }
}

class _ChatTab extends StatefulWidget {
  const _ChatTab({required this.viewModel});

  final MissionControlViewModel viewModel;

  @override
  State<_ChatTab> createState() => _ChatTabState();
}

class _ChatTabState extends State<_ChatTab> {
  final _controller = TextEditingController();

  @override
  void dispose() {
    _controller.dispose();
    super.dispose();
  }

  Future<void> _submit() async {
    final text = _controller.text.trim();
    if (text.isEmpty) return;
    _controller.clear();
    await widget.viewModel.sendChat(text);
  }

  @override
  Widget build(BuildContext context) {
    final l10n = AppLocalizations.of(context)!;
    final theme = Theme.of(context);
    final history = widget.viewModel.chatHistory;

    return Column(
      children: [
        Padding(
          padding: const EdgeInsets.fromLTRB(16, 10, 16, 4),
          child: SingleChildScrollView(
            scrollDirection: Axis.horizontal,
            child: Row(
              children: [
                ...widget.viewModel.sessionIds.map(
                  (id) => Padding(
                    padding: const EdgeInsets.only(right: 8),
                    child: ChoiceChip(
                      label: Text(id),
                      selected: id == widget.viewModel.activeSession,
                      onSelected: (_) => widget.viewModel.selectSession(id),
                    ),
                  ),
                ),
                ActionChip(
                  key: const ValueKey('new_session_chip'),
                  avatar: const Icon(Icons.add, size: 16),
                  label: Text(l10n.chatNewSession),
                  onPressed: () {
                    final id =
                        'session-${DateTime.now().millisecondsSinceEpoch % 10000}';
                    widget.viewModel.selectSession(id);
                  },
                ),
              ],
            ),
          ),
        ),
        Expanded(
          child: history.isEmpty
              ? Center(
                  child: Padding(
                    padding: const EdgeInsets.all(24),
                    child: Column(
                      mainAxisSize: MainAxisSize.min,
                      children: [
                        Text(
                          l10n.chatHeroTitle,
                          style: theme.textTheme.headlineSmall,
                        ),
                        const SizedBox(height: 8),
                        Text(
                          l10n.chatHeroSubtitle,
                          textAlign: TextAlign.center,
                          style: theme.textTheme.bodyMedium?.copyWith(
                            color: theme.colorScheme.onSurfaceVariant,
                          ),
                        ),
                      ],
                    ),
                  ),
                )
              : ListView.builder(
                  padding: const EdgeInsets.all(16),
                  itemCount: history.length,
                  itemBuilder: (context, index) {
                    final turn = history[index];
                    final isUser = turn.role == 'user';
                    return Align(
                      alignment:
                          isUser ? Alignment.centerRight : Alignment.centerLeft,
                      child: Card(
                        color: isUser
                            ? theme.colorScheme.primaryContainer
                            : theme.colorScheme.surfaceContainerHigh,
                        margin: const EdgeInsets.only(bottom: 10),
                        child: Padding(
                          padding: const EdgeInsets.all(12),
                          child: Text(turn.content),
                        ),
                      ),
                    );
                  },
                ),
        ),
        if (widget.viewModel.sendingChat) const LinearProgressIndicator(),
        Padding(
          padding: const EdgeInsets.all(14),
          child: Row(
            children: [
              Expanded(
                child: TextField(
                  key: const ValueKey('chat_prompt_field'),
                  controller: _controller,
                  onSubmitted: (_) => _submit(),
                  decoration: InputDecoration(
                    hintText: l10n.chatInputHint,
                    border: OutlineInputBorder(
                      borderRadius: BorderRadius.circular(14),
                    ),
                  ),
                ),
              ),
              const SizedBox(width: 10),
              FilledButton.icon(
                key: const ValueKey('chat_send_button'),
                onPressed: widget.viewModel.sendingChat ? null : _submit,
                icon: const Icon(Icons.send),
                label: Text(l10n.chatSend),
              ),
            ],
          ),
        ),
      ],
    );
  }
}

class _WorkspaceTab extends StatelessWidget {
  const _WorkspaceTab({required this.viewModel});

  final MissionControlViewModel viewModel;

  Future<void> _openFileEditor(BuildContext context, WorkspaceEntry entry) async {
    final initialContent = await viewModel.readWorkspaceFile(entry.relPath);
    if (!context.mounted) return;
    await showDialog<void>(
      context: context,
      builder: (_) => _FileEditorDialog(
        relPath: entry.relPath,
        initialContent: initialContent,
        onSave: (content) => viewModel.writeWorkspaceFile(entry.relPath, content),
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    final l10n = AppLocalizations.of(context)!;
    final entries = viewModel.workspaceEntries;
    return ListView(
      padding: const EdgeInsets.all(20),
      children: [
        Row(
          children: [
            Expanded(
              child: Text(
                '/${viewModel.currentRelPath}',
                style: Theme.of(context).textTheme.titleMedium,
              ),
            ),
            FilledButton.tonalIcon(
              key: const ValueKey('workspace_up_button'),
              onPressed: viewModel.currentRelPath.isEmpty
                  ? null
                  : viewModel.navigateWorkspaceUp,
              icon: const Icon(Icons.arrow_upward),
              label: Text(l10n.workspaceUp),
            ),
          ],
        ),
        const SizedBox(height: 12),
        if (entries.isEmpty)
          Text(l10n.workspaceEmpty)
        else
          ...entries.map(
            (entry) => Card(
              margin: const EdgeInsets.only(bottom: 8),
              child: ListTile(
                leading: Icon(
                  entry.isDir ? Icons.folder : Icons.description_outlined,
                  color: entry.isDir
                      ? const Color(0xFFFBBF24)
                      : const Color(0xFF38BDF8),
                ),
                title: Text(entry.name),
                subtitle: entry.relPath != entry.name
                    ? Text(entry.relPath)
                    : null,
                trailing: entry.isDir
                    ? const Icon(Icons.chevron_right)
                    : Text('${entry.sizeBytes} B'),
                onTap: entry.isDir
                    ? () => viewModel.openWorkspaceDir(entry.relPath)
                    : () => _openFileEditor(context, entry),
              ),
            ),
          ),
      ],
    );
  }
}

class _FileEditorDialog extends StatefulWidget {
  const _FileEditorDialog({
    required this.relPath,
    required this.initialContent,
    required this.onSave,
  });

  final String relPath;
  final String initialContent;
  final Future<String> Function(String content) onSave;

  @override
  State<_FileEditorDialog> createState() => _FileEditorDialogState();
}

class _FileEditorDialogState extends State<_FileEditorDialog> {
  late final _controller = TextEditingController(text: widget.initialContent);

  @override
  void dispose() {
    _controller.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final l10n = AppLocalizations.of(context)!;
    return AlertDialog(
      title: Text(widget.relPath),
      content: SizedBox(
        width: 520,
        height: 320,
        child: TextField(
          key: const ValueKey('file_editor_field'),
          controller: _controller,
          maxLines: null,
          expands: true,
          style: const TextStyle(fontFamily: 'monospace', fontSize: 12.5),
        ),
      ),
      actions: [
        TextButton(
          onPressed: () => Navigator.of(context).pop(),
          child: Text(l10n.purgeCancel),
        ),
        FilledButton(
          key: const ValueKey('file_editor_save_btn'),
          onPressed: () async {
            await widget.onSave(_controller.text);
            if (context.mounted) Navigator.of(context).pop();
          },
          child: Text(l10n.fileSave),
        ),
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

class _FactoryTab extends StatefulWidget {
  const _FactoryTab({required this.viewModel});

  final MissionControlViewModel viewModel;

  @override
  State<_FactoryTab> createState() => _FactoryTabState();
}

class _FactoryTabState extends State<_FactoryTab> {
  final _commitController = TextEditingController();

  @override
  void dispose() {
    _commitController.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final l10n = AppLocalizations.of(context)!;
    final theme = Theme.of(context);
    final viewModel = widget.viewModel;
    final runs = viewModel.factoryRuns.reversed.toList();
    final review = viewModel.gitReview;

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
        Wrap(
          spacing: 10,
          runSpacing: 10,
          children: [
            FilledButton.tonal(
              key: const ValueKey('factory_explore_btn'),
              onPressed: viewModel.runningFactory
                  ? null
                  : () => viewModel.runFactoryTask('explore'),
              child: Text(l10n.factoryRunExplore),
            ),
            FilledButton.tonal(
              onPressed: viewModel.runningFactory
                  ? null
                  : () => viewModel.runFactoryTask('review'),
              child: Text(l10n.factoryRunReview),
            ),
            FilledButton.tonal(
              onPressed: viewModel.runningFactory
                  ? null
                  : () => viewModel.runFactoryTask('ratchet'),
              child: Text(l10n.factoryRunRatchet),
            ),
            FilledButton.tonal(
              key: const ValueKey('factory_icm_scaffold_btn'),
              onPressed: viewModel.runningFactory
                  ? null
                  : () => viewModel.runFactoryTask('icm_scaffold'),
              child: Text(l10n.factoryRunIcmScaffold),
            ),
            FilledButton.tonal(
              key: const ValueKey('factory_icm_validate_btn'),
              onPressed: viewModel.runningFactory
                  ? null
                  : () => viewModel.runFactoryTask('icm_validate'),
              child: Text(l10n.factoryRunIcmValidate),
            ),
            FilledButton(
              key: const ValueKey('factory_chaos_btn'),
              onPressed: viewModel.runningFactory
                  ? null
                  : () => viewModel.runFactoryTask('chaos_probe'),
              child: Text(l10n.factoryRunChaos),
            ),
          ],
        ),
        if (viewModel.runningFactory) ...[
          const SizedBox(height: 12),
          const LinearProgressIndicator(),
        ],
        const SizedBox(height: 16),
        ...runs.map(
          (run) => Card(
            margin: const EdgeInsets.only(bottom: 10),
            child: ListTile(
              leading: Icon(
                run.checksPassed ? Icons.check_circle : Icons.error_outline,
                color: run.checksPassed
                    ? const Color(0xFF34D399)
                    : theme.colorScheme.error,
              ),
              title: Text('#${run.runId} [${run.taskKind}] ${run.status}'),
              subtitle: Text(run.summary),
            ),
          ),
        ),
        const SizedBox(height: 16),
        Card(
          child: Padding(
            padding: const EdgeInsets.all(16),
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Row(
                  children: [
                    Expanded(
                      child: Text(
                        l10n.gitReviewTitle,
                        style: theme.textTheme.titleMedium,
                      ),
                    ),
                    FilledButton.tonal(
                      key: const ValueKey('git_refresh_diff_btn'),
                      onPressed: viewModel.refreshGitReview,
                      child: Text(l10n.gitRefreshDiff),
                    ),
                  ],
                ),
                if (review != null) ...[
                  const SizedBox(height: 10),
                  Text(
                    review.diffText.isEmpty
                        ? review.statusLines.join('\n')
                        : review.diffText,
                    maxLines: 8,
                    overflow: TextOverflow.ellipsis,
                    style: const TextStyle(fontFamily: 'monospace', fontSize: 12),
                  ),
                ],
                const SizedBox(height: 12),
                Row(
                  children: [
                    Expanded(
                      child: TextField(
                        key: const ValueKey('git_commit_msg_field'),
                        controller: _commitController,
                        decoration: InputDecoration(
                          hintText: l10n.gitCommitHint,
                          isDense: true,
                          border: OutlineInputBorder(
                            borderRadius: BorderRadius.circular(12),
                          ),
                        ),
                      ),
                    ),
                    const SizedBox(width: 10),
                    FilledButton(
                      key: const ValueKey('git_commit_btn'),
                      onPressed: () async {
                        final msg = _commitController.text.trim();
                        if (msg.isEmpty) return;
                        await viewModel.commitGitChanges(msg);
                        _commitController.clear();
                      },
                      child: Text(l10n.gitCommitButton),
                    ),
                  ],
                ),
                if (viewModel.gitCommitStatus != null) ...[
                  const SizedBox(height: 8),
                  Text(viewModel.gitCommitStatus!),
                ],
              ],
            ),
          ),
        ),
        const SizedBox(height: 16),
        Card(
          child: Padding(
            padding: const EdgeInsets.all(16),
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Row(
                  children: [
                    const Expanded(
                      child: Text(
                        'PANOPTIKON Integrity (31 Modules)',
                        style: TextStyle(fontWeight: FontWeight.w600),
                      ),
                    ),
                    OutlinedButton.icon(
                      key: const ValueKey('refresh_summary_btn'),
                      onPressed: viewModel.refreshPanoptikonSummary,
                      icon: const Icon(Icons.summarize_outlined, size: 18),
                      label: const Text('Summary'),
                    ),
                    const SizedBox(width: 8),
                    OutlinedButton.icon(
                      key: const ValueKey('probe_moloch_btn'),
                      onPressed: () =>
                          viewModel.runMolochPreflight('force-push'),
                      icon: const Icon(Icons.gavel_outlined, size: 18),
                      label: const Text('MOLOCH'),
                    ),
                    const SizedBox(width: 8),
                    OutlinedButton.icon(
                      key: const ValueKey('refresh_pins_status_btn'),
                      onPressed: viewModel.refreshPanoptikonPinsStatus,
                      icon: const Icon(Icons.push_pin_outlined, size: 18),
                      label: const Text('Pins'),
                    ),
                    const SizedBox(width: 8),
                    OutlinedButton.icon(
                      key: const ValueKey('refresh_gorgon_btn'),
                      onPressed: viewModel.refreshGorgonTrend,
                      icon: const Icon(Icons.trending_up_outlined, size: 18),
                      label: const Text('Gorgon'),
                    ),
                    const SizedBox(width: 8),
                    OutlinedButton.icon(
                      key: const ValueKey('refresh_panoptikon_btn'),
                      onPressed: viewModel.refreshPanoptikon,
                      icon: const Icon(Icons.verified_user_outlined, size: 18),
                      label: const Text('Scan'),
                    ),
                  ],
                ),
                const SizedBox(height: 8),
                if (viewModel.panoptikonSummary != null)
                  Padding(
                    padding: const EdgeInsets.only(bottom: 6),
                    child: Text(
                      'Baseline: ${viewModel.panoptikonSummary!['panoptes_score'] ?? 1000}/1000 '
                      '(${viewModel.panoptikonSummary!['is_clean'] == true ? 'CLEAN' : 'ISSUES'})',
                    ),
                  ),
                if (viewModel.panoptikonPinsStatus != null)
                  Padding(
                    padding: const EdgeInsets.only(bottom: 6),
                    child: Text(
                      'Pinned Files: ${viewModel.panoptikonPinsStatus!['count'] ?? 0} '
                      '(${((viewModel.panoptikonPinsStatus!['drifts'] as List?) ?? const []).length} drifts)',
                    ),
                  ),
                if (viewModel.molochPreflight != null)
                  Padding(
                    padding: const EdgeInsets.only(bottom: 6),
                    child: Text(
                      'MOLOCH Gate: ${viewModel.molochPreflight!['blocked'] == true ? 'BLOCKED' : 'ALLOWED'}',
                    ),
                  ),
                if (viewModel.gorgonTrend != null)
                  Padding(
                    padding: const EdgeInsets.only(bottom: 6),
                    child: Text(
                      'Gorgon Trend: ${(viewModel.gorgonTrend!['trend'] as Map?)?['sample_count'] ?? 0} scans'
                      ' • avg ${(viewModel.gorgonTrend!['trend'] as Map?)?['avg_score'] ?? 0}/1000'
                      ' • delta ${(viewModel.gorgonTrend!['trend'] as Map?)?['score_delta'] ?? 0}',
                    ),
                  ),
                if (viewModel.panoptikonScan == null)
                  const Text('Tap Scan to evaluate all 31 integrity modules.')
                else ...[
                  Text(
                    'PANOPTES: ${viewModel.panoptikonScan!['panoptes_score'] ?? 1000}/1000'
                    ' • ${viewModel.panoptikonScan!['passed'] ?? 0} ok'
                    ' • ${viewModel.panoptikonScan!['warned'] ?? 0} warn'
                    ' • ${viewModel.panoptikonScan!['blocked'] ?? 0} block',
                  ),
                  if (viewModel.panoptikonPins != null)
                    Padding(
                      padding: const EdgeInsets.only(top: 4),
                      child: Text(
                        'Pinned invariants: ${(viewModel.panoptikonPins!['pins'] as List?)?.length ?? 0}'
                        ' • Drifts: ${(viewModel.panoptikonPins!['drifts'] as List?)?.length ?? 0}',
                      ),
                    ),
                ],
              ],
            ),
          ),
        ),
        const SizedBox(height: 16),
        Card(
          child: Padding(
            padding: const EdgeInsets.all(16),
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Row(
                  children: [
                    const Expanded(
                      child: Text(
                        'Reliability & SANJAY Defense Matrix',
                        style: TextStyle(fontWeight: FontWeight.w600),
                      ),
                    ),
                    OutlinedButton.icon(
                      key: const ValueKey('probe_paragon_btn'),
                      onPressed: viewModel.refreshSanjayParagon,
                      icon: const Icon(Icons.bolt_outlined, size: 18),
                      label: const Text('Paragon'),
                    ),
                    const SizedBox(width: 8),
                    OutlinedButton.icon(
                      key: const ValueKey('probe_sentinel_btn'),
                      onPressed: viewModel.refreshSanjaySentinel,
                      icon: const Icon(Icons.radar_outlined, size: 18),
                      label: const Text('Sentinel'),
                    ),
                    const SizedBox(width: 8),
                    OutlinedButton.icon(
                      key: const ValueKey('probe_cmd_res_btn'),
                      onPressed: viewModel.refreshSanjayCommandAndResilience,
                      icon: const Icon(Icons.memory_outlined, size: 18),
                      label: const Text('Hub'),
                    ),
                    const SizedBox(width: 8),
                    OutlinedButton.icon(
                      key: const ValueKey('probe_bus_gov_btn'),
                      onPressed: viewModel.refreshSanjayBusAndGovernance,
                      icon: const Icon(Icons.hub_outlined, size: 18),
                      label: const Text('Bus'),
                    ),
                    const SizedBox(width: 8),
                    OutlinedButton.icon(
                      key: const ValueKey('probe_babel_btn'),
                      onPressed: () =>
                          viewModel.normalizeBabelText('Thamo status dekh'),
                      icon: const Icon(Icons.translate_outlined, size: 18),
                      label: const Text('Babel'),
                    ),
                    const SizedBox(width: 8),
                    OutlinedButton.icon(
                      key: const ValueKey('probe_pafm_btn'),
                      onPressed: () => viewModel.checkSanjayPafm(impaired: 12),
                      icon: const Icon(Icons.crisis_alert_outlined, size: 18),
                      label: const Text('PAFM'),
                    ),
                    const SizedBox(width: 8),
                    OutlinedButton.icon(
                      key: const ValueKey('refresh_defense_reliability_btn'),
                      onPressed: viewModel.refreshDefenseAndReliability,
                      icon: const Icon(Icons.shield_outlined, size: 18),
                      label: const Text('Sync'),
                    ),
                  ],
                ),
                const SizedBox(height: 8),
                if (viewModel.reliabilityStatus == null &&
                    viewModel.sanjayStatus == null &&
                    viewModel.sanjayPafm == null &&
                    viewModel.babelResult == null)
                  const Text(
                    'Tap Sync to fetch MOP entropy thresholds, SANJAY 28, and PANOPTIKON 31 status.',
                  )
                else ...[
                  if (viewModel.sanjayBus != null)
                    Padding(
                      padding: const EdgeInsets.only(bottom: 4),
                      child: Text(
                        'B.O.P. Bus: ${viewModel.sanjayBus!['online'] == true ? 'ONLINE' : 'OFFLINE'} • '
                        'epoch ${viewModel.sanjayBus!['active_epoch'] ?? 1} • '
                        'peers ${viewModel.sanjayBus!['online_peers'] ?? 0}',
                      ),
                    ),
                  if (viewModel.sanjayGovernance != null)
                    Padding(
                      padding: const EdgeInsets.only(bottom: 4),
                      child: Text(
                        'Governance: T2 ${viewModel.sanjayGovernance!['t2_default_timeout_secs'] ?? 120}s • '
                        'Dead-Reckoning ${viewModel.sanjayGovernance!['dead_reckoning_lockdown'] == true ? 'LOCKED' : 'CLEAR'}',
                      ),
                    ),
                  if (viewModel.sanjayResilience != null)
                    Padding(
                      padding: const EdgeInsets.only(bottom: 4),
                      child: Text(
                        'Anubis Ledger: ${viewModel.sanjayResilience!['ledger_len'] ?? 0} entries '
                        '(${viewModel.sanjayResilience!['chain_valid'] == true ? 'VALID' : 'BROKEN'})',
                      ),
                    ),
                  if (viewModel.sanjaySentinel != null)
                    Padding(
                      padding: const EdgeInsets.only(bottom: 4),
                      child: Text(
                        'Sentinel: ${viewModel.sanjaySentinel!['alert_count'] ?? 0} alerts • '
                        '${viewModel.sanjaySentinel!['canary_count'] ?? 0} canaries',
                      ),
                    ),
                  if (viewModel.sanjayParagon != null)
                    Padding(
                      padding: const EdgeInsets.only(bottom: 4),
                      child: Text(
                        'Paragon: ${viewModel.sanjayParagon!['pafm_active'] == true ? 'PAFM' : 'NOMINAL'} • '
                        'cache ${viewModel.sanjayParagon!['cache_len'] ?? 0} (${viewModel.sanjayParagon!['total_cache_lookups'] ?? 0} lookups)',
                      ),
                    ),
                  if (viewModel.babelResult != null)
                    Padding(
                      padding: const EdgeInsets.only(bottom: 4),
                      child: Text(
                        'Babel (${viewModel.babelResult!['detected_script_or_dialect'] ?? 'unknown'}): '
                        '${((viewModel.babelResult!['normalized_tokens'] as List?) ?? const []).join(', ')}',
                      ),
                    ),
                  if (viewModel.sanjayPafm != null)
                    Padding(
                      padding: const EdgeInsets.only(bottom: 4),
                      child: Text(
                        'PAFM: ${viewModel.sanjayPafm!['active'] == true ? 'ACTIVE (T3 SUSPENDED)' : 'STANDBY'} '
                        '(${viewModel.sanjayPafm!['impaired_count'] ?? 0}/${viewModel.sanjayPafm!['total_modules'] ?? 28})',
                      ),
                    ),
                  if (viewModel.reliabilityStatus != null)
                    Text(
                      'Reliability (${viewModel.reliabilityStatus!['framework'] ?? 'arXiv:2603.29231v1'}): '
                      'sec@1=${((viewModel.reliabilityStatus!['security_adjusted_reliability_at_1'] as num?) ?? 1.0).toStringAsFixed(2)} • '
                      'MOP H*=${(viewModel.reliabilityStatus!['thresholds'] as Map?)?['mop_theta_h_bits'] ?? 1.711} bits',
                    ),
                  if (viewModel.sanjayStatus != null)
                    Padding(
                      padding: const EdgeInsets.only(top: 4),
                      child: Text(
                        'SANJAY Layer: ${viewModel.sanjayStatus!['total_modules'] ?? 28} / 28 active',
                      ),
                    ),
                  if (viewModel.panoptikonStatus != null)
                    Padding(
                      padding: const EdgeInsets.only(top: 4),
                      child: Text(
                        'PANOPTIKON Suite: ${viewModel.panoptikonStatus!['total_modules'] ?? 31} / 31 active',
                      ),
                    ),
                ],
              ],
            ),
          ),
        ),
        const SizedBox(height: 16),
        Card(
          child: Padding(
            padding: const EdgeInsets.all(16),
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Row(
                  children: [
                    const Expanded(
                      child: Text(
                        'History & Undo',
                        style: TextStyle(fontWeight: FontWeight.w600),
                      ),
                    ),
                    OutlinedButton.icon(
                      key: const ValueKey('refresh_tx_btn'),
                      onPressed: viewModel.refreshPatchTransactions,
                      icon: const Icon(Icons.history, size: 18),
                      label: const Text('Refresh'),
                    ),
                  ],
                ),
                const SizedBox(height: 8),
                if (viewModel.txReadiness != null)
                  Padding(
                    padding: const EdgeInsets.only(bottom: 8),
                    child: Text(
                      'Rollback readiness (${viewModel.txReadiness!['tx_id'] ?? ''}): '
                      '${viewModel.txReadiness!['ready'] == true ? 'CLEAN' : 'DIVERGED'}',
                    ),
                  ),
                if (viewModel.patchTransactions.isEmpty)
                  const Text(
                    'No saved history yet.',
                  )
                else
                  for (final tx in viewModel.patchTransactions)
                    Padding(
                      padding: const EdgeInsets.only(top: 6),
                      child: Row(
                        children: [
                          Expanded(
                            child: Text(
                              '${tx['description'] ?? tx['tx_id']} • ${tx['status'] ?? 'unknown'}',
                              overflow: TextOverflow.ellipsis,
                            ),
                          ),
                          if (tx['status'] == 'applied') ...[
                            OutlinedButton(
                              onPressed: () => viewModel.checkPatchTxReadiness(
                                (tx['tx_id'] ?? '').toString(),
                              ),
                              child: const Text('Check'),
                            ),
                            const SizedBox(width: 6),
                            OutlinedButton(
                              onPressed: () => viewModel
                                  .rollbackPatchTransaction(
                                    (tx['tx_id'] ?? '').toString(),
                                  ),
                              child: const Text('Undo'),
                            ),
                          ],
                        ],
                      ),
                    ),
              ],
            ),
          ),
        ),
        const SizedBox(height: 16),
        Card(
          child: Padding(
            padding: const EdgeInsets.all(16),
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Row(
                  children: [
                    const Expanded(
                      child: Text(
                        'Handoffs',
                        style: TextStyle(fontWeight: FontWeight.w600),
                      ),
                    ),
                    OutlinedButton.icon(
                      key: const ValueKey('refresh_handoffs_btn'),
                      onPressed: viewModel.refreshHarnessesAndHandoffs,
                      icon: const Icon(Icons.swap_horiz, size: 18),
                      label: const Text('Refresh'),
                    ),
                  ],
                ),
                const SizedBox(height: 8),
                if (viewModel.acpHarnesses.isEmpty)
                  const Text('Tap Refresh to inspect local skills.')
                else
                  Wrap(
                    spacing: 8,
                    runSpacing: 6,
                    children: [
                      for (final h in viewModel.acpHarnesses)
                        Chip(
                          label: Text(
                            '${(h['spec'] as Map?)?['display_name'] ?? 'skill'} • ${h['installed'] == true ? 'installed' : 'missing'}',
                          ),
                        ),
                    ],
                  ),
                const SizedBox(height: 8),
                if (viewModel.handoffs.isEmpty)
                  const Text('No task handoff packets recorded yet.')
                else
                  for (final p in viewModel.handoffs)
                    Padding(
                      padding: const EdgeInsets.only(top: 4),
                      child: Text(
                        '${p['from_harness']} -> ${p['to_harness']}: ${p['goal']}',
                        overflow: TextOverflow.ellipsis,
                      ),
                    ),
              ],
            ),
          ),
        ),
      ],
    );
  }
}

class _PrivacyTab extends StatefulWidget {
  const _PrivacyTab({required this.viewModel});

  final MissionControlViewModel viewModel;

  @override
  State<_PrivacyTab> createState() => _PrivacyTabState();
}

class _PrivacyTabState extends State<_PrivacyTab> {
  late final _modelController =
      TextEditingController(text: widget.viewModel.provider.modelId);
  late final _urlController =
      TextEditingController(text: widget.viewModel.provider.baseUrl);
  final _keyController = TextEditingController();
  late String _protocol = widget.viewModel.provider.protocol;

  @override
  void dispose() {
    _modelController.dispose();
    _urlController.dispose();
    _keyController.dispose();
    super.dispose();
  }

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
      widget.viewModel.markLocalDataPurged();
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
                Text(l10n.providerTitle, style: theme.textTheme.titleLarge),
                const SizedBox(height: 12),
                DropdownButtonFormField<String>(
                  initialValue: _protocol,
                  items: const [
                    DropdownMenuItem(value: 'ollama', child: Text('Ollama')),
                    DropdownMenuItem(value: 'gemini', child: Text('Gemini')),
                    DropdownMenuItem(value: 'openai', child: Text('OpenAI')),
                    DropdownMenuItem(
                      value: 'anthropic',
                      child: Text('Anthropic'),
                    ),
                  ],
                  onChanged: (v) {
                    if (v != null) setState(() => _protocol = v);
                  },
                ),
                const SizedBox(height: 10),
                TextField(
                  controller: _modelController,
                  decoration: InputDecoration(labelText: l10n.providerModelLabel),
                ),
                const SizedBox(height: 10),
                TextField(
                  controller: _urlController,
                  decoration: InputDecoration(
                    labelText: l10n.providerBaseUrlLabel,
                  ),
                ),
                const SizedBox(height: 14),
                FilledButton(
                  key: const ValueKey('save_provider_button'),
                  onPressed: () => widget.viewModel.saveProvider(
                    protocol: _protocol,
                    modelId: _modelController.text,
                    baseUrl: _urlController.text,
                    apiKey: _keyController.text,
                  ),
                  child: Text(l10n.providerSaveButton),
                ),
                if (widget.viewModel.providerSaved) ...[
                  const SizedBox(height: 8),
                  Text(
                    l10n.providerSavedNotice,
                    style: TextStyle(color: theme.colorScheme.primary),
                  ),
                ],
              ],
            ),
          ),
        ),
        const SizedBox(height: 12),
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
                if (widget.viewModel.localDataPurged) ...[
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
