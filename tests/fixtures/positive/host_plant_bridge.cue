// Cross-contract validation uniting observerkernel, host projection, gemini projection, and plant contract.
package positive

import (
	"list"
	"github.com/fatb4f/kernel/kernel:observerkernel"
	"github.com/fatb4f/kernel/projections/host"
	"github.com/fatb4f/kernel/projections/gemini"
	"github.com/fatb4f/kernel/host-brain:plant"
)

// 1. Concrete instantiation of host-brain/plant_contract.cue
host_plant_instance: plant.#WorkstationContract & {
	plant: {
		panes: {
			editor: args: ["--listen", "/run/user/1000/nvim.sock"]
		}
		services: {
			telemetryd: grpc_uds: "/run/user/1000/telemetryd.sock"
		}
	}
	controller: {
		bridge: {
			edge_rev:        "95018159ac01"
			transport:       "stdio"
			eval_timeout_ms: 150
		}
		watchdogs: {
			max_turns_per_worker: 25
			max_respawns:         2
		}
		weaver: {
			promotion_gate: {
				rule_id:                  "host.worker.max_turns"
				min_soak_samples:         100
				observed_samples:         250
				real_traffic_false_pos:   0
				hypotheses_run:           3
				hypotheses_matched:       3
				synthetic_leaked_to_prod: 0
				eligible_for_promotion:   true
			}
		}
	}
}

// 2. Concrete instantiation of daemon_consolidation_contract.cue
consolidation_instance: observerkernel.#DaemonConsolidationSpec & {}

// 3. Cross-contract parity assertions between host_projection and host_plant_instance
cross_contract_parity: {
	eval_timeout_match: host.host_projection.innerLoop.bridge.evalTimeoutMs & host_plant_instance.controller.bridge.eval_timeout_ms
	max_respawns_match: host.host_projection.innerLoop.hysteresis.maxRespawns & host_plant_instance.controller.watchdogs.max_respawns
	max_turns_match:    host.host_runtime_bindings.worker_bounds.max_turns_per_worker & host_plant_instance.controller.watchdogs.max_turns_per_worker
	raw_prompt_match:   host.host_projection.telemetry.captureRawPrompts & host_plant_instance.plant.services.telemetryd.capture_raw_prompts
	quarantine_match:   host.host_projection.telemetry.quarantineDropAttr & host_plant_instance.plant.services.telemetryd.quarantine_drop_attr
	shadow_mode_match:  host.host_projection.telemetry.liveCheckShadow & host_plant_instance.controller.weaver.live_check_shadow
	gemara_hot_match:   host.host_projection.gemaraProjection.hotPathAllowed & host_plant_instance.controller.gemara_hot_path
	server_mem_match:   host.host_runtime_bindings.systemd_slices["app-agy-server.slice"].mem_max & host_plant_instance.plant.services.agy_server.memory_max
}

// 4. Verify every SyntheticHypothesis in host and gemini projections targets a declared ruleId
_hostRuleIds: [for r in host.host_projection.telemetry.rules {r.id}]
host_hypothesis_refs: {
	for i, h in host.host_projection.telemetry.hypotheses {
		"\(i)": {
			rule_exists: list.Contains(_hostRuleIds, h.ruleId) & true
			quarantined: h.quarantineAttrs["agy.synthetic.hypothesis"] & true
		}
	}
}

_geminiRuleIds: [for r in gemini.gemini_customize_labs_projection.telemetry.rules {r.id}]
gemini_hypothesis_refs: {
	for i, h in gemini.gemini_customize_labs_projection.telemetry.hypotheses {
		"\(i)": {
			rule_exists: list.Contains(_geminiRuleIds, h.ruleId) & true
			quarantined: h.quarantineAttrs["agy.synthetic.hypothesis"] & true
		}
	}
}
