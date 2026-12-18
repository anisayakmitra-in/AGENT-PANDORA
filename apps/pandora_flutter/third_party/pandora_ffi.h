// Copyright (c) 2026 AGENT-PANDORA Contributors
// Licensed under GPL-3.0-or-later

#ifndef PANDORA_FFI_H
#define PANDORA_FFI_H

#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

/// Computes bounded JEPA surprise z-score from raw prediction error and running stats.
double pandora_jepa_surprise_z(double raw_mse, double running_mean, double running_std);

/// Computes cockpit health ratio in [0.0, 1.0].
double pandora_cockpit_health_score(uint32_t healthy_panels, uint32_t total_panels);

/// Returns 1 if path containment holds, 0 if traversal is detected.
int32_t pandora_verify_root_containment(const char* root_path, const char* candidate_path);

#ifdef __cplusplus
}
#endif

#endif // PANDORA_FFI_H
