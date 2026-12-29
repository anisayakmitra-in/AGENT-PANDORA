// Copyright (c) 2026 AGENT-PANDORA Contributors
// Licensed under GPL-3.0-or-later

import 'package:go_router/go_router.dart';

import '../ui/features/mission_control/view_models/mission_control_vm.dart';
import '../ui/features/mission_control/views/mission_control_view.dart';

GoRouter createAppRouter(MissionControlViewModel viewModel) {
  return GoRouter(
    initialLocation: '/overview',
    routes: [
      StatefulShellRoute.indexedStack(
        builder: (context, state, navigationShell) => MissionControlShellView(
          navigationShell: navigationShell,
          viewModel: viewModel,
        ),
        branches: [
          StatefulShellBranch(
            routes: [
              GoRoute(
                path: '/overview',
                builder: (context, state) => MissionControlBranchBody(
                  branchIndex: 0,
                  viewModel: viewModel,
                ),
              ),
            ],
          ),
          StatefulShellBranch(
            routes: [
              GoRoute(
                path: '/chat',
                builder: (context, state) => MissionControlBranchBody(
                  branchIndex: 1,
                  viewModel: viewModel,
                ),
              ),
            ],
          ),
          StatefulShellBranch(
            routes: [
              GoRoute(
                path: '/workspace',
                builder: (context, state) => MissionControlBranchBody(
                  branchIndex: 2,
                  viewModel: viewModel,
                ),
              ),
            ],
          ),
          StatefulShellBranch(
            routes: [
              GoRoute(
                path: '/jepa',
                builder: (context, state) => MissionControlBranchBody(
                  branchIndex: 3,
                  viewModel: viewModel,
                ),
              ),
            ],
          ),
          StatefulShellBranch(
            routes: [
              GoRoute(
                path: '/factory',
                builder: (context, state) => MissionControlBranchBody(
                  branchIndex: 4,
                  viewModel: viewModel,
                ),
              ),
            ],
          ),
          StatefulShellBranch(
            routes: [
              GoRoute(
                path: '/privacy',
                builder: (context, state) => MissionControlBranchBody(
                  branchIndex: 5,
                  viewModel: viewModel,
                ),
              ),
            ],
          ),
        ],
      ),
      GoRoute(
        path: '/software-factory',
        redirect: (context, state) => '/factory',
      ),
      GoRoute(
        path: '/tasks',
        redirect: (context, state) => '/factory',
      ),
      GoRoute(
        path: '/mission-control',
        redirect: (context, state) => '/overview',
      ),
      GoRoute(
        path: '/activity',
        redirect: (context, state) => '/overview',
      ),
      GoRoute(
        path: '/settings',
        redirect: (context, state) => '/privacy',
      ),
      GoRoute(
        path: '/panel/:kind',
        builder: (context, state) => PanelDetailView(
          panelKind: state.pathParameters['kind'] ?? 'Unknown',
        ),
      ),
    ],
  );
}
