import 'package:flutter/material.dart';

import '../view_models/mission_control_vm.dart';

class MissionControlView extends StatefulWidget {
  const MissionControlView({super.key, required this.viewModel});

  final MissionControlViewModel viewModel;

  @override
  State<MissionControlView> createState() => _MissionControlViewState();
}

class _MissionControlViewState extends State<MissionControlView> {
  int _selectedIndex = 0;

  @override
  void initState() {
    super.initState();
    widget.viewModel.refresh();
  }

  @override
  Widget build(BuildContext context) {
    return ListenableBuilder(
      listenable: widget.viewModel,
      builder: (context, _) {
        return LayoutBuilder(
          builder: (context, constraints) {
            final isWide = constraints.maxWidth >= 720;
            final body = _buildTabBody(context, isWide);

            return Scaffold(
              appBar: AppBar(
                title: const Text('AGENT-PANDORA Studio'),
                actions: [
                  IconButton(
                    tooltip: 'Refresh Telemetry',
                    onPressed: widget.viewModel.refresh,
                    icon: const Icon(Icons.refresh),
                  ),
                ],
              ),
              body: isWide
                  ? Row(
                      children: [
                        NavigationRail(
                          selectedIndex: _selectedIndex,
                          onDestinationSelected: (i) =>
                              setState(() => _selectedIndex = i),
                          labelType: NavigationRailLabelType.all,
                          destinations: const [
                            NavigationRailDestination(
                              icon: Icon(Icons.dashboard_outlined),
                              selectedIcon: Icon(Icons.dashboard),
                              label: Text('Cockpit'),
                            ),
                            NavigationRailDestination(
                              icon: Icon(Icons.gpp_good_outlined),
                              selectedIcon: Icon(Icons.gpp_good),
                              label: Text('Privacy'),
                            ),
                          ],
                        ),
                        const VerticalDivider(width: 1),
                        Expanded(child: body),
                      ],
                    )
                  : body,
              bottomNavigationBar: isWide
                  ? null
                  : NavigationBar(
                      selectedIndex: _selectedIndex,
                      onDestinationSelected: (i) =>
                          setState(() => _selectedIndex = i),
                      destinations: const [
                        NavigationDestination(
                          icon: Icon(Icons.dashboard_outlined),
                          selectedIcon: Icon(Icons.dashboard),
                          label: 'Cockpit',
                        ),
                        NavigationDestination(
                          icon: Icon(Icons.gpp_good_outlined),
                          selectedIcon: Icon(Icons.gpp_good),
                          label: 'Privacy',
                        ),
                      ],
                    ),
            );
          },
        );
      },
    );
  }

  Widget _buildTabBody(BuildContext context, bool isWide) {
    if (_selectedIndex == 1) {
      return _PrivacyView(viewModel: widget.viewModel);
    }
    final vm = widget.viewModel;
    if (vm.loading) {
      return const Center(child: CircularProgressIndicator());
    }
    final t = vm.telemetry;
    if (t == null) {
      return Center(
        child: Padding(
          padding: const EdgeInsets.all(24),
          child: Card(
            child: Padding(
              padding: const EdgeInsets.all(20),
              child: Column(
                mainAxisSize: MainAxisSize.min,
                children: [
                  const Icon(Icons.sensors_off, size: 36),
                  const SizedBox(height: 12),
                  Text(
                    vm.error ?? 'Local Cockpit offline (127.0.0.1:8787)',
                    textAlign: TextAlign.center,
                  ),
                  const SizedBox(height: 12),
                  FilledButton.icon(
                    onPressed: vm.refresh,
                    icon: const Icon(Icons.refresh),
                    label: const Text('Retry Loopback'),
                  ),
                ],
              ),
            ),
          ),
        ),
      );
    }

    return Padding(
      padding: const EdgeInsets.all(16),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Wrap(
            spacing: 12,
            runSpacing: 12,
            children: [
              _KpiTile(label: 'Panels', value: '${t.panelCount}'),
              _KpiTile(label: 'Healthy', value: '${t.healthyPanels}'),
              _KpiTile(
                label: 'JEPA Surprise (z)',
                value: t.jepaSurprise.toStringAsFixed(3),
              ),
              _KpiTile(
                label: 'VICReg Loss',
                value: t.jepaVicregLoss.toStringAsFixed(4),
              ),
            ],
          ),
          const SizedBox(height: 16),
          Expanded(
            child: GridView.builder(
              gridDelegate: SliverGridDelegateWithFixedCrossAxisCount(
                crossAxisCount: isWide ? 3 : 1,
                childAspectRatio: isWide ? 2.4 : 3.2,
                crossAxisSpacing: 12,
                mainAxisSpacing: 12,
              ),
              itemCount: t.panels.length,
              itemBuilder: (context, index) {
                final panel = t.panels[index];
                return Card(
                  child: ListTile(
                    title: Text(panel.title),
                    subtitle: Text(panel.health),
                  ),
                );
              },
            ),
          ),
        ],
      ),
    );
  }
}

class _KpiTile extends StatelessWidget {
  const _KpiTile({required this.label, required this.value});

  final String label;
  final String value;

  @override
  Widget build(BuildContext context) {
    return Card(
      child: Padding(
        padding: const EdgeInsets.symmetric(horizontal: 16, vertical: 12),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Text(label, style: Theme.of(context).textTheme.labelMedium),
            const SizedBox(height: 4),
            Text(value, style: Theme.of(context).textTheme.titleLarge),
          ],
        ),
      ),
    );
  }
}

class _PrivacyView extends StatelessWidget {
  const _PrivacyView({required this.viewModel});

  final MissionControlViewModel viewModel;

  @override
  Widget build(BuildContext context) {
    return ListView(
      padding: const EdgeInsets.all(20),
      children: [
        const Card(
          child: ListTile(
            title: Text('Zero Telemetry & Loopback-Only'),
            subtitle: Text(
              'Zero analytics, zero tracking cookies, zero children data. Loopback 127.0.0.1 only.',
            ),
          ),
        ),
        const SizedBox(height: 12),
        Card(
          child: Padding(
            padding: const EdgeInsets.all(16),
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                const Text(
                  'Local Data Deletion',
                  style: TextStyle(fontWeight: FontWeight.w600),
                ),
                const SizedBox(height: 8),
                FilledButton.tonal(
                  onPressed: () async {
                    final confirmed = await showDialog<bool>(
                      context: context,
                      builder: (ctx) => AlertDialog(
                        title: const Text('Delete local state?'),
                        content: const Text(
                          'Clears cached telemetry state from this app session.',
                        ),
                        actions: [
                          TextButton(
                            onPressed: () => Navigator.of(ctx).pop(false),
                            child: const Text('Cancel'),
                          ),
                          FilledButton(
                            onPressed: () => Navigator.of(ctx).pop(true),
                            child: const Text('Delete'),
                          ),
                        ],
                      ),
                    );
                    if (confirmed == true) {
                      viewModel.markLocalDataPurged();
                    }
                  },
                  child: const Text('Delete Local Data'),
                ),
                if (viewModel.localDataPurged)
                  const Padding(
                    padding: EdgeInsets.only(top: 8),
                    child: Text('Local session data cleared.'),
                  ),
              ],
            ),
          ),
        ),
      ],
    );
  }
}
