# semconv/policies/kernel_invariants.rego
# OpenTelemetry Weaver V2 after_resolution Rego policies enforcing External Observer
# Kernel telemetry invariants across both default resolved (V1 view) and --v2
# materialized registry views.
package after_resolution

import rego.v1

# Mirrors observerkernel.#DefaultRedactedKeys in kernel/kernel_contract.cue.
# None of these raw prompt, credential, or PII keys may ever be exported as
# OpenTelemetry semantic convention attributes.
forbidden_redacted_keys := {
	"gen_ai.prompt",
	"gen_ai.completion",
	"auth.token",
	"authorization",
	"password",
	"api_key",
	"pii.raw",
}

# Every span in the cue.bridge.* namespace MUST declare these Gemara Layer 2/3/5/6
# governance attributes and telemetry.source with requirement_level: required.
required_bridge_span_attrs := {
	"gemara.policy.id",
	"gemara.control.id",
	"gemara.assessment_requirement.id",
	"gemara.evaluation.result",
	"gemara.enforcement.action",
	"telemetry.source",
}

# ---------------------------------------------------------------------------
# Dual-mode registry normalization (supports both default and --v2 views)
# ---------------------------------------------------------------------------

# All attributes defined or attached anywhere in the resolved registry.
all_defined_attributes contains {"key": attr.name, "type": attr.type} if {
	some group in input.groups
	some attr in group.attributes
}

all_defined_attributes contains {"key": attr.key, "type": attr.type} if {
	some attr in input.registry.attributes
}

all_defined_attributes contains {"key": attr.key, "type": attr.type} if {
	some span in input.registry.spans
	some attr in span.attributes
}

all_defined_attributes contains {"key": attr.key, "type": attr.type} if {
	some metric in input.registry.metrics
	some attr in metric.attributes
}

all_defined_attributes contains {"key": attr.key, "type": attr.type} if {
	some event in input.registry.events
	some attr in event.attributes
}

all_defined_attributes contains {"key": attr.key, "type": attr.type} if {
	some entity in input.registry.entities
	some attr in entity.attributes
}

all_defined_attributes contains {"key": attr.key, "type": attr.type} if {
	some group in input.registry.attribute_groups
	some attr in group.attributes
}

# Extract canonical span name for V1 resolved groups.
v1_span_name(group) := group.name if {
	is_string(group.name)
	group.name != ""
} else := trim_prefix(group.id, "span.")

# All cue.bridge.* span names declared in the registry.
bridge_span_names contains span_name if {
	some group in input.groups
	group.type == "span"
	span_name := v1_span_name(group)
	startswith(span_name, "cue.bridge.")
}

bridge_span_names contains span.type if {
	some span in input.registry.spans
	startswith(span.type, "cue.bridge.")
}

# Check whether a cue.bridge.* span declares attr_key as required.
bridge_span_has_required_attr(span_name, attr_key) if {
	some group in input.groups
	group.type == "span"
	v1_span_name(group) == span_name
	some attr in group.attributes
	attr.name == attr_key
	attr.requirement_level == "required"
}

bridge_span_has_required_attr(span_name, attr_key) if {
	some span in input.registry.spans
	span.type == span_name
	some attr in span.attributes
	attr.key == attr_key
	attr.requirement_level == "required"
}

has_synthetic_hypothesis_bool if {
	some attr in all_defined_attributes
	attr.key == "agy.synthetic.hypothesis"
	attr.type == "boolean"
}

has_telemetry_source_string if {
	some attr in all_defined_attributes
	attr.key == "telemetry.source"
	attr.type == "string"
}

# ---------------------------------------------------------------------------
# Policy Rules
# ---------------------------------------------------------------------------

# 1. Redaction Invariant: #DefaultRedactedKeys must never be exported as OTel attributes.
deny contains {
	"id": "kernel_forbidden_redacted_attribute",
	"level": "violation",
	"message": sprintf(
		"Forbidden redacted attribute key '%s' must never be defined in the semconv registry (observerkernel.#DefaultRedactedKeys; capture_raw_prompts == false).",
		[attr.key],
	),
	"context": {
		"attribute_key": attr.key,
	},
} if {
	some attr in all_defined_attributes
	lower(attr.key) in forbidden_redacted_keys
}

# 2. Bridge Span Governance Invariant: every cue.bridge.* span MUST require all
#    Gemara Layer 2/3/5/6 attributes and telemetry.source.
deny contains {
	"id": "kernel_cue_bridge_missing_required_attribute",
	"level": "violation",
	"signal_type": "span",
	"signal_name": span_name,
	"message": sprintf(
		"Span '%s' in namespace 'cue.bridge.*' MUST declare '%s' with requirement_level: required.",
		[span_name, req_attr],
	),
	"context": {
		"span_name": span_name,
		"missing_attribute": req_attr,
	},
} if {
	some span_name in bridge_span_names
	some req_attr in required_bridge_span_attrs
	not bridge_span_has_required_attr(span_name, req_attr)
}

# 3a. Quarantine Invariant: agy.synthetic.hypothesis (boolean) MUST be declared.
deny contains {
	"id": "kernel_missing_quarantine_attribute",
	"level": "violation",
	"message": "Registry MUST declare 'agy.synthetic.hypothesis' with type 'boolean' so observerd-redact synthetic quarantine isolation (syntheticLeakedToProd == 0) is schema-backed.",
	"context": {
		"required_attribute": "agy.synthetic.hypothesis",
		"expected_type": "boolean",
	},
} if {
	not has_synthetic_hypothesis_bool
}

# 3b. Anti-Recursion Invariant: telemetry.source (string) MUST be declared.
deny contains {
	"id": "kernel_missing_antirecursion_attribute",
	"level": "violation",
	"message": "Registry MUST declare 'telemetry.source' with type 'string' so Weaver live-check anti-recursion (telemetry.source != \"weaver.live_check\") is schema-backed.",
	"context": {
		"required_attribute": "telemetry.source",
		"expected_type": "string",
	},
} if {
	not has_telemetry_source_string
}
