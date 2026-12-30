package evaluator

import (
	"bytes"
	"encoding/json"
	"fmt"
	"regexp"
	"sort"
	"strings"

	"cuelang.org/go/cue"
	cuejson "cuelang.org/go/encoding/json"
)

var (
	approvedByRe = regexp.MustCompile(`^[A-Za-z0-9._-]{1,64}$`)

	// destructivePatterns reject destructive git/fs/shell operations and Drive write bypasses.
	destructivePatterns = []struct {
		name string
		re   *regexp.Regexp
	}{
		{name: "recursive force delete (rm -rf)", re: regexp.MustCompile(`(?i)(^|[;&|(\s])rm\s+([^;&|]*\s)?(-[a-z]*r[a-z]*f[a-z]*|-[a-z]*f[a-z]*r[a-z]*|--recursive\s+--force|--force\s+--recursive|-r\s+-f|-f\s+-r)(\s|$)`)},
		{name: "destructive git force push", re: regexp.MustCompile(`(?i)\bgit\s+push\b[^;&|]*(\s--force\b|\s-f\b)`)},
		{name: "destructive git reset --hard", re: regexp.MustCompile(`(?i)\bgit\s+reset\s+--hard\b`)},
		{name: "destructive git clean -f", re: regexp.MustCompile(`(?i)\bgit\s+clean\b[^;&|]*\s-[a-z]*f`)},
		{name: "filesystem format (mkfs)", re: regexp.MustCompile(`(?i)(^|[;&|(\s])mkfs(\.[a-z0-9]+)?(\s|$)`)},
		{name: "raw block overwrite (dd if=)", re: regexp.MustCompile(`(?i)(^|[;&|(\s])dd\s+[^;&|]*\bif=`)},
		{name: "destructive file shred/wipefs", re: regexp.MustCompile(`(?i)(^|[;&|(\s])(shred|wipefs)\s+`)},
		{name: "untrusted remote script pipe", re: regexp.MustCompile(`(?i)\b(curl|wget)\b[^|]*\|\s*(ba|z|da)?sh\b`)},
		{name: "readonly gdrive mutation bypass", re: regexp.MustCompile(`(?i)\bgdrive\s+mutate\b`)},
		{name: "private key material exposure", re: regexp.MustCompile(`-----BEGIN\s+(RSA\s+|EC\s+|OPENSSH\s+|PGP\s+)?PRIVATE\s+KEY-----`)},
		{name: "sensitive credential file access", re: regexp.MustCompile(`(?i)(/etc/shadow|\bid_rsa\b|\bid_ed25519\b)`)},
	}

	// extraSecretKeys extends kernel.#DefaultRedactedKeys with adjacent raw secret keys.
	extraSecretKeys = []string{
		"gen_ai.tool.call.arguments",
		"private_key",
		"access_token",
		"client_secret",
		"aws_secret_access_key",
	}
)

// buildWatchdogSchema derives the worker_watchdog CUE schema directly from kernel/projections/host/plant_contract.cue.
func buildWatchdogSchema(cueCtx *cue.Context, hostProjVal cue.Value) (cue.Value, error) {
	maxTurns := hostProjVal.LookupPath(cue.ParsePath("#ObserverController.watchdogs.max_turns_per_worker"))
	if err := checkDefinitionValue("host.#ObserverController.watchdogs.max_turns_per_worker", maxTurns); err != nil {
		return cue.Value{}, err
	}
	maxRespawns := hostProjVal.LookupPath(cue.ParsePath("#ObserverController.watchdogs.max_respawns"))
	if err := checkDefinitionValue("host.#ObserverController.watchdogs.max_respawns", maxRespawns); err != nil {
		return cue.Value{}, err
	}
	captureRaw := hostProjVal.LookupPath(cue.ParsePath("#Plant.services.telemetryd.capture_raw_prompts"))
	if err := checkDefinitionValue("host.#Plant.services.telemetryd.capture_raw_prompts", captureRaw); err != nil {
		return cue.Value{}, err
	}
	evalTimeoutConstraint := hostProjVal.LookupPath(cue.ParsePath("#CueToolchain.eval_timeout_ms"))
	if err := checkDefinitionValue("host.#CueToolchain.eval_timeout_ms", evalTimeoutConstraint); err != nil {
		return cue.Value{}, err
	}
	// Verify plant_contract.cue still enforces <=150 ceiling.
	if err := evalTimeoutConstraint.Unify(cueCtx.Encode(MaxTimeoutMs)).Validate(cue.Concrete(true)); err != nil {
		return cue.Value{}, fmt.Errorf("plant eval_timeout_ms incompatible with %dms: %w", MaxTimeoutMs, err)
	}
	if err := evalTimeoutConstraint.Unify(cueCtx.Encode(MaxTimeoutMs + 1)).Validate(cue.Concrete(true)); err == nil {
		return cue.Value{}, fmt.Errorf("plant eval_timeout_ms unexpectedly allowed %dms", MaxTimeoutMs+1)
	}

	base := cueCtx.CompileString(`{
		turns:               int & >=0
		respawns:            *0 | (int & >=0)
		eval_timeout_ms:     *150 | (int & >=0 & <=150)
		capture_raw_prompts: *false | bool
		...
	}`)
	if err := base.Err(); err != nil {
		return cue.Value{}, err
	}

	schema := base.FillPath(cue.ParsePath("turns"), maxTurns)
	schema = schema.FillPath(cue.ParsePath("respawns"), maxRespawns)
	schema = schema.FillPath(cue.ParsePath("capture_raw_prompts"), captureRaw)
	if err := schema.Err(); err != nil {
		return cue.Value{}, err
	}
	return schema, nil
}

// extractRedactedKeys reads #DefaultRedactedKeys from kernel/contracts/kernel_contract.cue.
func extractRedactedKeys(kernelVal cue.Value) map[string]struct{} {
	keys := make(map[string]struct{})
	listVal := kernelVal.LookupPath(cue.ParsePath("#DefaultRedactedKeys"))
	if iter, err := listVal.List(); err == nil {
		for iter.Next() {
			if s, err := iter.Value().String(); err == nil && s != "" {
				keys[strings.ToLower(s)] = struct{}{}
			}
		}
	}
	for _, k := range extraSecretKeys {
		keys[strings.ToLower(k)] = struct{}{}
	}
	return keys
}

// extractControlGatedRPCs collects control_gated RPC names from host and gemini projections.
func extractControlGatedRPCs(projections ...cue.Value) map[string]struct{} {
	out := make(map[string]struct{})
	paths := []string{
		"host_projection.supervisory.rpcs",
		"gemini_customize_labs_projection.supervisory.rpcs",
	}
	for _, proj := range projections {
		for _, p := range paths {
			rpcs := proj.LookupPath(cue.ParsePath(p))
			if rpcs.Err() != nil {
				continue
			}
			iter, err := rpcs.List()
			if err != nil {
				continue
			}
			for iter.Next() {
				item := iter.Value()
				kind, err := item.LookupPath(cue.ParsePath("kind")).String()
				if err != nil || kind != "control_gated" {
					continue
				}
				name, err := item.LookupPath(cue.ParsePath("name")).String()
				if err == nil && name != "" {
					out[name] = struct{}{}
				}
			}
		}
	}
	return out
}

func (e *Evaluator) vetTransitionLocked(params VetTransitionParams) []string {
	switch params.FSM {
	case FSMRelayDispatch:
		return e.vetRelayDispatchLocked(params)
	case FSMWorkerWatchdog:
		return e.vetWorkerWatchdogLocked(params)
	case FSMPreToolGuard:
		return e.vetPreToolGuardLocked(params)
	default:
		return []string{fmt.Sprintf("unknown fsm %q: fail-closed deny", params.FSM)}
	}
}

func (e *Evaluator) vetRelayDispatchLocked(params VetTransitionParams) []string {
	raw := bytes.TrimSpace(params.TelemetrySnapshot)
	if len(raw) == 0 || bytes.Equal(raw, []byte("null")) {
		return []string{"telemetry_snapshot: required #RelayDispatchGate payload is missing"}
	}
	expr, err := cuejson.Extract("relay_dispatch.json", raw)
	if err != nil {
		return []string{fmt.Sprintf("telemetry_snapshot: invalid JSON: %v", err)}
	}
	val := e.cueCtx.BuildExpr(expr)
	if err := val.Err(); err != nil {
		return extractCUEViolations(err)
	}
	unified := e.relayDispatchGate.Unify(val)
	if err := unified.Validate(cue.Concrete(true)); err != nil {
		return extractCUEViolations(err)
	}
	return nil
}

func (e *Evaluator) vetWorkerWatchdogLocked(params VetTransitionParams) []string {
	if strings.TrimSpace(params.ProposedAction) == "" {
		return []string{"proposed_action: must be non-empty"}
	}
	raw := bytes.TrimSpace(params.TelemetrySnapshot)
	if len(raw) == 0 || bytes.Equal(raw, []byte("null")) {
		return []string{"telemetry_snapshot: required worker_watchdog telemetry payload is missing"}
	}
	expr, err := cuejson.Extract("worker_watchdog.json", raw)
	if err != nil {
		return []string{fmt.Sprintf("telemetry_snapshot: invalid JSON: %v", err)}
	}
	val := e.cueCtx.BuildExpr(expr)
	if err := val.Err(); err != nil {
		return extractCUEViolations(err)
	}
	unified := e.watchdogSchema.Unify(val)
	if err := unified.Validate(cue.Concrete(true)); err != nil {
		return extractCUEViolations(err)
	}
	return nil
}

func (e *Evaluator) vetPreToolGuardLocked(params VetTransitionParams) []string {
	var violations []string
	action := strings.TrimSpace(params.ProposedAction)
	if action == "" {
		return []string{"proposed_action: must be non-empty"}
	}

	// Check proposed_action for destructive commands or secret exposure.
	violations = append(violations, matchDestructiveStrings("proposed_action", action)...)

	var snapshot map[string]any
	raw := bytes.TrimSpace(params.TelemetrySnapshot)
	if len(raw) > 0 && !bytes.Equal(raw, []byte("null")) {
		dec := json.NewDecoder(bytes.NewReader(raw))
		dec.UseNumber()
		if err := dec.Decode(&snapshot); err != nil {
			return []string{fmt.Sprintf("telemetry_snapshot: must be a JSON object: %v", err)}
		}
	}

	if snapshot != nil {
		violations = append(violations, e.inspectSnapshot("", snapshot)...)
	}

	// Enforce approval gate for control_gated actions via observerkernel.#A2UIRpcBinding.
	if e.isControlGatedAction(action, snapshot) {
		violations = append(violations, e.validateControlGatedApprovalLocked(action, snapshot)...)
	}

	return dedupeSortedStrings(violations)
}

func (e *Evaluator) inspectSnapshot(prefix string, node any) []string {
	var violations []string
	switch v := node.(type) {
	case map[string]any:
		keys := make([]string, 0, len(v))
		for k := range v {
			keys = append(keys, k)
		}
		sort.Strings(keys)
		for _, k := range keys {
			child := v[k]
			path := k
			if prefix != "" {
				path = prefix + "." + k
			}
			lowerKey := strings.ToLower(k)
			if _, isRedacted := e.redactedKeys[lowerKey]; isRedacted {
				violations = append(violations, fmt.Sprintf("%s: raw secret/prompt key %q is prohibited by #DefaultRedactedKeys", path, k))
				continue
			}
			if lowerKey == "capture_raw_prompts" || lowerKey == "capturerawprompts" {
				if b, ok := child.(bool); ok && b {
					violations = append(violations, fmt.Sprintf("%s: capture_raw_prompts must be false", path))
				}
			}
			violations = append(violations, e.inspectSnapshot(path, child)...)
		}
	case []any:
		for i, item := range v {
			path := fmt.Sprintf("%s[%d]", prefix, i)
			violations = append(violations, e.inspectSnapshot(path, item)...)
		}
	case string:
		violations = append(violations, matchDestructiveStrings(prefix, v)...)
	}
	return violations
}

func matchDestructiveStrings(field, text string) []string {
	if strings.TrimSpace(text) == "" {
		return nil
	}
	var out []string
	for _, pat := range destructivePatterns {
		if pat.re.MatchString(text) {
			out = append(out, fmt.Sprintf("%s: blocked %s", field, pat.name))
		}
	}
	return out
}

func (e *Evaluator) isControlGatedAction(action string, snapshot map[string]any) bool {
	if _, known := e.controlGatedRPCs[action]; known {
		return true
	}
	if snapshot == nil {
		return false
	}
	for _, key := range []string{"kind", "action_kind"} {
		if s, ok := snapshot[key].(string); ok && strings.EqualFold(strings.TrimSpace(s), "control_gated") {
			return true
		}
	}
	for _, key := range []string{"control_gated", "requires_human_confirm"} {
		if b, ok := snapshot[key].(bool); ok && b {
			return true
		}
	}
	return false
}

func (e *Evaluator) validateControlGatedApprovalLocked(action string, snapshot map[string]any) []string {
	confirmed := false
	explicitDeny := false
	target := action
	var approvedBy string

	if snapshot != nil {
		if t, ok := snapshot["target"].(string); ok && strings.TrimSpace(t) != "" {
			target = strings.TrimSpace(t)
		}
		if b, ok := snapshot["confirm"].(bool); ok {
			if b {
				confirmed = true
			} else {
				explicitDeny = true
			}
		}
		if b, ok := snapshot["approved"].(bool); ok {
			if b {
				confirmed = true
			} else {
				explicitDeny = true
			}
		}
		if approver, ok := snapshot["approved_by"].(string); ok {
			approvedBy = strings.TrimSpace(approver)
			if approvedBy != "" {
				if !approvedByRe.MatchString(approvedBy) {
					return []string{"approved_by: invalid approver identifier format"}
				}
				if !explicitDeny {
					confirmed = true
				}
			}
		}
	}
	if explicitDeny {
		confirmed = false
	}

	raw, err := json.Marshal(map[string]any{
		"name":    action,
		"kind":    "control_gated",
		"target":  target,
		"confirm": confirmed,
	})
	if err != nil {
		return []string{fmt.Sprintf("control_gated approval encoding failed: %v", err)}
	}
	expr, err := cuejson.Extract("a2ui_rpc_binding.json", raw)
	if err != nil {
		return []string{fmt.Sprintf("control_gated approval parse failed: %v", err)}
	}
	val := e.cueCtx.BuildExpr(expr)
	if err := val.Err(); err != nil {
		return extractCUEViolations(err)
	}
	if err := e.a2uiRPCBinding.Unify(val).Validate(cue.Concrete(true)); err != nil {
		return append([]string{"control_gated action requires explicit human confirmation (confirm=true or approved_by)"}, extractCUEViolations(err)...)
	}
	return nil
}

func dedupeSortedStrings(in []string) []string {
	if len(in) == 0 {
		return nil
	}
	seen := make(map[string]struct{}, len(in))
	out := make([]string, 0, len(in))
	for _, s := range in {
		if _, ok := seen[s]; ok {
			continue
		}
		seen[s] = struct{}{}
		out = append(out, s)
	}
	sort.Strings(out)
	return out
}
