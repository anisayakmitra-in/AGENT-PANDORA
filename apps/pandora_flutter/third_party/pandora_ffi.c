// Copyright (c) 2026 AGENT-PANDORA Contributors
// Licensed under GPL-3.0-or-later

#include "pandora_ffi.h"
#include <math.h>
#include <string.h>

double pandora_jepa_surprise_z(double prediction_error, double baseline_std) {
  if (baseline_std <= 1e-9) {
    return 0.0;
  }
  return fabs(prediction_error) / baseline_std;
}

double pandora_cockpit_health_score(uint32_t healthy_panels, uint32_t total_panels) {
  if (total_panels == 0) {
    return 0.0;
  }
  double ratio = (double)healthy_panels / (double)total_panels;
  if (ratio < 0.0) return 0.0;
  if (ratio > 1.0) return 1.0;
  return ratio * 100.0;
}

int32_t pandora_verify_root_containment(const char* root_path, const char* candidate_path) {
  if (root_path == NULL || candidate_path == NULL) {
    return 0;
  }
  size_t root_len = strlen(root_path);
  if (root_len == 0 || strncmp(root_path, candidate_path, root_len) != 0) {
    return 0;
  }
  if (strstr(candidate_path, "..") != NULL) {
    return 0;
  }
  char next = candidate_path[root_len];
  return (next == '\0' || next == '/' || next == '\\') ? 1 : 0;
}
