package evaluator

import (
	"bytes"
	"context"
	"encoding/json"
	"fmt"
	"io"
	"path/filepath"
	"strings"

	"cuelang.org/go/cue"
	cuejson "cuelang.org/go/encoding/json"
)

const (
	BrainKindCrossBrainTurn   = "cross_brain_turn"
	BrainKindLedgerEntry      = "ledger_entry"
	BrainKindWorkspaceBinding = "workspace_binding"
)

// BrainVetResult reports a fail-closed validation verdict for a Drive-bound brain or workspace JSON artifact.
type BrainVetResult struct {
	Verdict        string   `json:"verdict"`
	ContractDigest string   `json:"contract_digest"`
	Violations     []string `json:"violations"`
}

// VetBrainArtifact validates a brain ledger entry, cross-brain kernel-bus turn, or workspace binding JSON
// against both the pre-compiled CUE edge contracts and shared guards.go redaction/destructive-pattern checks.
func (e *Evaluator) VetBrainArtifact(ctx context.Context, kind, filename string, payload []byte) BrainVetResult {
	evalCtx, cancel := context.WithTimeout(ctx, e.timeout)
	defer cancel()

	type outcome struct {
		violations []string
	}
	resCh := make(chan outcome, 1)
	go func() {
		if e.beforeEvalHook != nil {
			e.beforeEvalHook(evalCtx)
		}
		if evalCtx.Err() != nil {
			return
		}
		e.evalMu.Lock()
		defer e.evalMu.Unlock()
		if evalCtx.Err() != nil {
			return
		}
		resCh <- outcome{violations: e.vetBrainArtifactLocked(kind, filename, payload)}
	}()

	var violations []string
	select {
	case out := <-resCh:
		violations = dedupeSortedStrings(out.violations)
	case <-evalCtx.Done():
		violations = []string{fmt.Sprintf("evaluation failed closed: %v (timeout=%dms)", evalCtx.Err(), e.timeout.Milliseconds())}
	}

	verdict := "deny"
	if len(violations) == 0 {
		verdict = "allow"
		violations = []string{}
	}

	if verdict == "allow" {
		if err := e.verifyVerdictInvariant(evalCtx, verdict, violations); err != nil {
			verdict = "deny"
			violations = []string{fmt.Sprintf("verdict contract check failed closed: %v", err)}
		}
	}

	return BrainVetResult{
		Verdict:        verdict,
		ContractDigest: e.contractDigest,
		Violations:     violations,
	}
}

func (e *Evaluator) vetBrainArtifactLocked(kind, filename string, payload []byte) []string {
	var schema cue.Value
	switch strings.TrimSpace(kind) {
	case BrainKindCrossBrainTurn:
		schema = e.crossBrainTurn
	case BrainKindLedgerEntry:
		schema = e.brainLedgerEntry
	case BrainKindWorkspaceBinding:
		schema = e.workspaceBinding
	default:
		return []string{fmt.Sprintf("unknown brain artifact kind %q: fail-closed deny", kind)}
	}

	raw := bytes.TrimSpace(payload)
	if len(raw) == 0 {
		return []string{"payload: empty JSON input"}
	}

	var obj map[string]any
	dec := json.NewDecoder(bytes.NewReader(raw))
	dec.UseNumber()
	if err := dec.Decode(&obj); err != nil {
		return []string{fmt.Sprintf("payload: invalid JSON object: %v", err)}
	}
	if err := dec.Decode(&struct{}{}); err != io.EOF {
		return []string{"payload: unexpected trailing data after JSON object"}
	}
	if obj == nil {
		return []string{"payload: JSON value must be an object"}
	}

	violations := e.inspectSnapshot("", obj)

	if kind == BrainKindCrossBrainTurn {
		violations = append(violations, e.validateCrossBrainFilenameLocked(filename, obj)...)
	}

	expr, err := cuejson.Extract(brainJSONName(filename), raw)
	if err != nil {
		violations = append(violations, fmt.Sprintf("payload: CUE JSON extract failed: %v", err))
		return violations
	}
	val := e.cueCtx.BuildExpr(expr)
	if err := val.Err(); err != nil {
		violations = append(violations, extractCUEViolations(err)...)
		return violations
	}
	if err := schema.Unify(val).Validate(cue.Concrete(true)); err != nil {
		violations = append(violations, extractCUEViolations(err)...)
	}
	return violations
}

func (e *Evaluator) validateCrossBrainFilenameLocked(filename string, obj map[string]any) []string {
	var violations []string
	trimmed := strings.TrimSpace(filename)
	if trimmed == "" {
		return []string{"filename: required for cross_brain_turn"}
	}
	if strings.ContainsAny(trimmed, `/\`) || filepath.Base(trimmed) != trimmed {
		return []string{fmt.Sprintf("filename: %q must be a base filename without path separators", trimmed)}
	}

	nameVal := e.cueCtx.Encode(trimmed)
	if err := e.kernelBusFilename.Unify(nameVal).Validate(cue.Concrete(true)); err != nil {
		violations = append(violations, append([]string{fmt.Sprintf("filename: %q violates #KernelBusFilename", trimmed)}, extractCUEViolations(err)...)...)
	}

	rawArtifacts, ok := obj["artifacts"]
	if !ok {
		return append(violations, "artifacts: required and must start with filename")
	}
	list, ok := rawArtifacts.([]any)
	if !ok || len(list) == 0 {
		return append(violations, "artifacts: must be a non-empty array starting with filename")
	}
	first, ok := list[0].(string)
	if !ok || first != trimmed {
		violations = append(violations, fmt.Sprintf("artifacts[0]: must equal filename %q (got %v)", trimmed, list[0]))
	}
	return violations
}

func brainJSONName(filename string) string {
	base := filepath.Base(strings.TrimSpace(filename))
	if base == "" || base == "." || base == "/" {
		return "brain_artifact.json"
	}
	return base
}
