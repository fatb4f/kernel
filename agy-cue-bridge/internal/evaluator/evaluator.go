package evaluator

import (
	"context"
	"crypto/sha256"
	"encoding/hex"
	"encoding/json"
	"errors"
	"fmt"
	"os"
	"path/filepath"
	"runtime/debug"
	"strings"
	"sync"
	"time"

	"cuelang.org/go/cue"
	"cuelang.org/go/cue/cuecontext"
	cueerrors "cuelang.org/go/cue/errors"
	"cuelang.org/go/cue/load"
	cuejson "cuelang.org/go/encoding/json"

	"github.com/fatb4f/kernel/agy-cue-bridge/internal/gemaralog"
	"github.com/fatb4f/kernel/agy-cue-bridge/internal/telemetry"
)

const (
	CUEChannel          = "edge"
	DefaultEdgeRev      = "95018159ac01"
	MinTimeoutMs        = 10
	MaxTimeoutMs        = 150
	DefaultTimeoutMs    = 150
	DefaultContractsDir = ".."

	FSMRelayDispatch  = "relay_dispatch"
	FSMWorkerWatchdog = "worker_watchdog"
	FSMPreToolGuard   = "pre_tool_guard"
)

// Config configures the CUE contract evaluator.
type Config struct {
	ContractsDir   string
	TimeoutMs      int
	GemaraPolicyID string
	EdgeRev        string
	OTLPEmitter    *telemetry.Emitter
}

// HealthResult matches cue.v1.Health result in kernel/specs/bridge-protocol.md.
type HealthResult struct {
	CUEChannel     string `json:"cue_channel"`
	EdgeRev        string `json:"edge_rev"`
	ContractDigest string `json:"contract_digest"`
	GemaraPolicyID string `json:"gemara_policy_id"`
}

// VetTransitionParams matches cue.v1.VetTransition params.
type VetTransitionParams struct {
	FSM               string          `json:"fsm"`
	CurrentState      string          `json:"current_state"`
	ProposedAction    string          `json:"proposed_action"`
	TelemetrySnapshot json.RawMessage `json:"telemetry_snapshot"`
	GemaraControlID   string          `json:"gemara_control_id,omitempty"`
}

// VetTransitionResult matches cue.v1.VetTransition result.
type VetTransitionResult struct {
	Verdict        string                            `json:"verdict"`
	ContractDigest string                            `json:"contract_digest"`
	Violations     []string                          `json:"violations"`
	EnforcementLog *gemaralog.EnforcementLogEnvelope `json:"enforcement_log"`
}

// EvalPromotionParams matches cue.v1.EvalPromotion params.
type EvalPromotionParams struct {
	RuleID            string `json:"rule_id"`
	MinSoakSamples    int    `json:"min_soak_samples"`
	SoakSamples       int    `json:"soak_samples"`
	FPCount           int    `json:"fp_count"`
	HypothesesRun     int    `json:"hypotheses_run"`
	HypothesesMatched int    `json:"hypotheses_matched"`
	LeakedSynthetic   int    `json:"leaked_synthetic"`
	GemaraControlID   string `json:"gemara_control_id,omitempty"`
}

// EvalPromotionResult matches cue.v1.EvalPromotion result.
type EvalPromotionResult struct {
	Eligible       bool                             `json:"eligible"`
	ContractDigest string                           `json:"contract_digest"`
	Violations     []string                         `json:"violations"`
	EvaluationLog  *gemaralog.EvaluationLogEnvelope `json:"evaluation_log"`
}

// ExportConfigParams matches cue.v1.ExportConfig params.
type ExportConfigParams struct {
	Target string `json:"target"`
	Format string `json:"format"`
}

// ExportConfigResult matches cue.v1.ExportConfig result.
type ExportConfigResult struct {
	Content string `json:"content"`
	SHA256  string `json:"sha256"`
}

// InvalidParamsError signals invalid caller parameters (mapped to JSON-RPC -32602).
type InvalidParamsError struct {
	Message string
}

func (e *InvalidParamsError) Error() string {
	return e.Message
}

// Evaluator holds pre-compiled CUE contract instances for low-latency, fail-closed evaluation.
type Evaluator struct {
	contractsDir   string
	contractDigest string
	edgeRev        string
	gemaraPolicyID string
	timeout        time.Duration
	otlp           *telemetry.Emitter

	// evalMu serializes access to the shared pre-compiled cue.Context and cue.Values.
	evalMu sync.Mutex

	cueCtx            *cue.Context
	kernelVal         cue.Value
	hostProjVal       cue.Value
	geminiProjVal     cue.Value
	relayDispatchGate cue.Value
	cueBridgeVerdict  cue.Value
	shadowPromoGate   cue.Value
	a2uiRPCBinding    cue.Value
	watchdogSchema    cue.Value
	crossBrainTurn    cue.Value
	brainLedgerEntry  cue.Value
	workspaceBinding  cue.Value
	kernelBusFilename cue.Value
	kernelBusPolicy   cue.Value

	redactedKeys     map[string]struct{}
	controlGatedRPCs map[string]struct{}

	// beforeEvalHook is an internal test hook to simulate slow evaluations and verify fail-closed timeouts.
	beforeEvalHook func(ctx context.Context)
}

// New initializes the evaluator by verifying CONTRACTS.sha256 and pre-compiling
// ./kernel/contracts, ./kernel/projections/host, and ./kernel/projections/gemini.
func New(cfg Config) (*Evaluator, error) {
	contractsDir, err := resolveContractsDir(cfg.ContractsDir)
	if err != nil {
		return nil, err
	}

	digest, err := computeContractsDigest(contractsDir)
	if err != nil {
		return nil, err
	}

	timeoutMs := clampTimeoutMs(cfg.TimeoutMs)
	policyID := strings.TrimSpace(cfg.GemaraPolicyID)
	if policyID == "" {
		policyID = gemaralog.DefaultPolicyID
	}
	edgeRev := strings.TrimSpace(cfg.EdgeRev)
	if edgeRev == "" {
		edgeRev = detectCUEEdgeRev()
	}

	cueCtx := cuecontext.New()
	loadCfg := &load.Config{
		Dir: contractsDir,
	}
	pkgArgs := []string{"./kernel/contracts", "./kernel/projections/host", "./kernel/projections/gemini"}
	insts := load.Instances(pkgArgs, loadCfg)
	if len(insts) != len(pkgArgs) {
		return nil, fmt.Errorf("expected %d CUE instances, loaded %d", len(pkgArgs), len(insts))
	}

	vals := make([]cue.Value, len(insts))
	for i, inst := range insts {
		if inst.Err != nil {
			return nil, fmt.Errorf("load CUE package %s: %w", pkgArgs[i], inst.Err)
		}
		v := cueCtx.BuildInstance(inst)
		if err := v.Err(); err != nil {
			return nil, fmt.Errorf("build CUE package %s: %w", pkgArgs[i], err)
		}
		if err := v.Validate(); err != nil {
			return nil, fmt.Errorf("validate CUE package %s: %w", pkgArgs[i], err)
		}
		vals[i] = v
	}

	kernelVal := vals[0]
	hostProjVal := vals[1]
	geminiProjVal := vals[2]

	relayDispatchGate := kernelVal.LookupPath(cue.ParsePath("#RelayDispatchGate"))
	if err := checkDefinitionValue("observerkernel.#RelayDispatchGate", relayDispatchGate); err != nil {
		return nil, err
	}
	cueBridgeVerdict := hostProjVal.LookupPath(cue.ParsePath("#CueBridgeVerdict"))
	if err := checkDefinitionValue("host.#CueBridgeVerdict", cueBridgeVerdict); err != nil {
		return nil, err
	}
	shadowPromoGate := kernelVal.LookupPath(cue.ParsePath("#ShadowPromotionGate"))
	if err := checkDefinitionValue("observerkernel.#ShadowPromotionGate", shadowPromoGate); err != nil {
		return nil, err
	}
	a2uiRPCBinding := kernelVal.LookupPath(cue.ParsePath("#A2UIRpcBinding"))
	if err := checkDefinitionValue("observerkernel.#A2UIRpcBinding", a2uiRPCBinding); err != nil {
		return nil, err
	}
	crossBrainTurn := kernelVal.LookupPath(cue.ParsePath("#CrossBrainTurn"))
	if err := checkDefinitionValue("observerkernel.#CrossBrainTurn", crossBrainTurn); err != nil {
		return nil, err
	}
	brainLedgerEntry := kernelVal.LookupPath(cue.ParsePath("#BrainLedgerEntry"))
	if err := checkDefinitionValue("observerkernel.#BrainLedgerEntry", brainLedgerEntry); err != nil {
		return nil, err
	}
	workspaceBinding := kernelVal.LookupPath(cue.ParsePath("#WorkspaceBinding"))
	if err := checkDefinitionValue("observerkernel.#WorkspaceBinding", workspaceBinding); err != nil {
		return nil, err
	}
	kernelBusFilename := kernelVal.LookupPath(cue.ParsePath("#KernelBusFilename"))
	if err := checkDefinitionValue("observerkernel.#KernelBusFilename", kernelBusFilename); err != nil {
		return nil, err
	}
	kernelBusPolicy := kernelVal.LookupPath(cue.ParsePath("#KernelBusAppendPolicy"))
	if err := checkDefinitionValue("observerkernel.#KernelBusAppendPolicy", kernelBusPolicy); err != nil {
		return nil, err
	}

	watchdogSchema, err := buildWatchdogSchema(cueCtx, hostProjVal)
	if err != nil {
		return nil, fmt.Errorf("build worker_watchdog schema from kernel/projections/host/plant_contract.cue: %w", err)
	}

	redactedKeys := extractRedactedKeys(kernelVal)
	controlGatedRPCs := extractControlGatedRPCs(hostProjVal, geminiProjVal)

	return &Evaluator{
		contractsDir:      contractsDir,
		contractDigest:    digest,
		edgeRev:           edgeRev,
		gemaraPolicyID:    policyID,
		timeout:           time.Duration(timeoutMs) * time.Millisecond,
		otlp:              cfg.OTLPEmitter,
		cueCtx:            cueCtx,
		kernelVal:         kernelVal,
		hostProjVal:       hostProjVal,
		geminiProjVal:     geminiProjVal,
		relayDispatchGate: relayDispatchGate,
		cueBridgeVerdict:  cueBridgeVerdict,
		shadowPromoGate:   shadowPromoGate,
		a2uiRPCBinding:    a2uiRPCBinding,
		watchdogSchema:    watchdogSchema,
		crossBrainTurn:    crossBrainTurn,
		brainLedgerEntry:  brainLedgerEntry,
		workspaceBinding:  workspaceBinding,
		kernelBusFilename: kernelBusFilename,
		kernelBusPolicy:   kernelBusPolicy,
		redactedKeys:      redactedKeys,
		controlGatedRPCs:  controlGatedRPCs,
	}, nil
}

// Timeout returns the effective bounded per-RPC evaluation timeout.
func (e *Evaluator) Timeout() time.Duration {
	return e.timeout
}

// ContractDigest returns the SHA-256 hex digest of CONTRACTS.sha256.
func (e *Evaluator) ContractDigest() string {
	return e.contractDigest
}

// Health implements cue.v1.Health.
func (e *Evaluator) Health(_ context.Context) HealthResult {
	return HealthResult{
		CUEChannel:     CUEChannel,
		EdgeRev:        e.edgeRev,
		ContractDigest: e.contractDigest,
		GemaraPolicyID: e.gemaraPolicyID,
	}
}

// VetTransition implements cue.v1.VetTransition with strict timeout and fail-closed semantics.
func (e *Evaluator) VetTransition(ctx context.Context, params VetTransitionParams) VetTransitionResult {
	start := time.Now().UTC()
	controlID := strings.TrimSpace(params.GemaraControlID)
	if controlID == "" {
		controlID = gemaralog.DefaultVetControlID
	}

	evalCtx, cancel := context.WithTimeout(ctx, e.timeout)
	defer cancel()

	type evalOutcome struct {
		violations []string
	}

	resCh := make(chan evalOutcome, 1)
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
		violations := e.vetTransitionLocked(params)
		resCh <- evalOutcome{violations: violations}
	}()

	var violations []string
	select {
	case out := <-resCh:
		violations = out.violations
	case <-evalCtx.Done():
		violations = []string{fmt.Sprintf("evaluation failed closed: %v (timeout=%dms)", evalCtx.Err(), e.timeout.Milliseconds())}
	}

	verdict := "deny"
	if len(violations) == 0 {
		verdict = "allow"
		violations = []string{}
	}

	// Self-verify verdict envelope against host.#CueBridgeVerdict invariant.
	if verdict == "allow" {
		if err := e.verifyVerdictInvariant(evalCtx, verdict, violations); err != nil {
			verdict = "deny"
			violations = []string{fmt.Sprintf("verdict contract check failed closed: %v", err)}
		}
	}

	end := time.Now().UTC()
	enfLog := gemaralog.BuildEnforcementLog(gemaralog.EnforcementInput{
		PolicyID:       e.gemaraPolicyID,
		ControlID:      controlID,
		FSM:            params.FSM,
		CurrentState:   params.CurrentState,
		ProposedAction: params.ProposedAction,
		Verdict:        verdict,
		ContractDigest: e.contractDigest,
		EdgeRev:        e.edgeRev,
		Violations:     violations,
		StartTime:      start,
		EndTime:        end,
	})

	e.emitSpan(telemetry.SpanRecord{
		Name:                    telemetry.SpanVetTransition,
		StartTime:               start,
		EndTime:                 end,
		PolicyID:                enfLog.PolicyID,
		ControlID:               enfLog.ControlID,
		AssessmentRequirementID: requirementIDFromControl(enfLog.ControlID),
		EvaluationResult:        enfLog.Result,
		EnforcementAction:       enfLog.Action,
		ExtraAttrs: map[string]string{
			"cue.bridge.fsm":             params.FSM,
			"cue.bridge.contract_digest": e.contractDigest,
		},
	})

	return VetTransitionResult{
		Verdict:        verdict,
		ContractDigest: e.contractDigest,
		Violations:     violations,
		EnforcementLog: enfLog,
	}
}

// EvalPromotion implements cue.v1.EvalPromotion against observerkernel.#ShadowPromotionGate.
func (e *Evaluator) EvalPromotion(ctx context.Context, params EvalPromotionParams) EvalPromotionResult {
	start := time.Now().UTC()
	controlID := strings.TrimSpace(params.GemaraControlID)
	if controlID == "" {
		controlID = gemaralog.DefaultEvalControlID
	}

	evalCtx, cancel := context.WithTimeout(ctx, e.timeout)
	defer cancel()

	type evalOutcome struct {
		violations []string
	}

	resCh := make(chan evalOutcome, 1)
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
		violations := e.evalPromotionLocked(params)
		resCh <- evalOutcome{violations: violations}
	}()

	var violations []string
	select {
	case out := <-resCh:
		violations = out.violations
	case <-evalCtx.Done():
		violations = []string{fmt.Sprintf("evaluation failed closed: %v (timeout=%dms)", evalCtx.Err(), e.timeout.Milliseconds())}
	}

	eligible := len(violations) == 0
	if eligible {
		violations = []string{}
	}

	end := time.Now().UTC()
	evalLog := gemaralog.BuildEvaluationLog(gemaralog.EvaluationInput{
		PolicyID:       e.gemaraPolicyID,
		ControlID:      controlID,
		RuleID:         params.RuleID,
		Eligible:       eligible,
		ContractDigest: e.contractDigest,
		EdgeRev:        e.edgeRev,
		Violations:     violations,
		Timestamp:      end,
	})

	enforcementAction := "deny"
	if eligible {
		enforcementAction = "allow"
	}

	e.emitSpan(telemetry.SpanRecord{
		Name:                    telemetry.SpanEvalPromotion,
		StartTime:               start,
		EndTime:                 end,
		PolicyID:                evalLog.PolicyID,
		ControlID:               evalLog.ControlID,
		AssessmentRequirementID: evalLog.AssessmentRequirementID,
		EvaluationResult:        evalLog.Result,
		EnforcementAction:       enforcementAction,
		ExtraAttrs: map[string]string{
			"cue.bridge.rule_id":         params.RuleID,
			"cue.bridge.contract_digest": e.contractDigest,
		},
	})

	return EvalPromotionResult{
		Eligible:       eligible,
		ContractDigest: e.contractDigest,
		Violations:     violations,
		EvaluationLog:  evalLog,
	}
}

func (e *Evaluator) evalPromotionLocked(params EvalPromotionParams) []string {
	if strings.TrimSpace(params.RuleID) == "" {
		return []string{"rule_id: must be non-empty"}
	}

	candidate := map[string]any{
		"ruleId":                params.RuleID,
		"minSoakSamples":        params.MinSoakSamples,
		"observedSamples":       params.SoakSamples,
		"realTrafficFalsePos":   params.FPCount,
		"hypothesesRun":         params.HypothesesRun,
		"hypothesesMatched":     params.HypothesesMatched,
		"syntheticLeakedToProd": params.LeakedSynthetic,
		"eligibleForPromotion":  true,
	}

	raw, err := json.Marshal(candidate)
	if err != nil {
		return []string{fmt.Sprintf("encode shadow promotion candidate: %v", err)}
	}
	expr, err := cuejson.Extract("shadow_promotion.json", raw)
	if err != nil {
		return []string{fmt.Sprintf("parse shadow promotion candidate: %v", err)}
	}
	val := e.cueCtx.BuildExpr(expr)
	if err := val.Err(); err != nil {
		return extractCUEViolations(err)
	}

	unified := e.shadowPromoGate.Unify(val)
	if err := unified.Validate(cue.Concrete(true)); err != nil {
		return extractCUEViolations(err)
	}
	return nil
}

func (e *Evaluator) verifyVerdictInvariant(ctx context.Context, verdict string, violations []string) error {
	if ctx.Err() != nil {
		return ctx.Err()
	}
	e.evalMu.Lock()
	defer e.evalMu.Unlock()
	if ctx.Err() != nil {
		return ctx.Err()
	}
	raw, err := json.Marshal(map[string]any{
		"verdict":         verdict,
		"contract_digest": e.contractDigest,
		"violations":      violations,
	})
	if err != nil {
		return err
	}
	expr, err := cuejson.Extract("verdict.json", raw)
	if err != nil {
		return err
	}
	val := e.cueCtx.BuildExpr(expr)
	if err := val.Err(); err != nil {
		return err
	}
	return e.cueBridgeVerdict.Unify(val).Validate(cue.Concrete(true))
}

func (e *Evaluator) emitSpan(rec telemetry.SpanRecord) {
	if e.otlp != nil {
		e.otlp.Emit(rec)
	}
}

// ClampTimeoutMs enforces the plant_contract.cue eval_timeout_ms ceiling (10..150).
func ClampTimeoutMs(ms int) int {
	return clampTimeoutMs(ms)
}

func clampTimeoutMs(ms int) int {
	if ms <= 0 {
		return DefaultTimeoutMs
	}
	if ms < MinTimeoutMs {
		return MinTimeoutMs
	}
	if ms > MaxTimeoutMs {
		return MaxTimeoutMs
	}
	return ms
}

func resolveContractsDir(dir string) (string, error) {
	candidates := []string{}
	if strings.TrimSpace(dir) != "" {
		candidates = append(candidates, dir)
	} else {
		candidates = append(candidates, ".", DefaultContractsDir)
	}

	for _, c := range candidates {
		abs, err := filepath.Abs(c)
		if err != nil {
			continue
		}
		if fileExists(filepath.Join(abs, "CONTRACTS.sha256")) && fileExists(filepath.Join(abs, "cue.mod", "module.cue")) {
			return abs, nil
		}
	}
	if strings.TrimSpace(dir) != "" {
		return "", fmt.Errorf("contracts directory %q missing CONTRACTS.sha256 or cue.mod/module.cue", dir)
	}
	return "", errors.New("could not locate contracts root containing CONTRACTS.sha256 and cue.mod/module.cue; pass --contracts-dir")
}

func computeContractsDigest(contractsDir string) (string, error) {
	manifestPath := filepath.Join(contractsDir, "CONTRACTS.sha256")
	data, err := os.ReadFile(manifestPath)
	if err != nil {
		return "", fmt.Errorf("read CONTRACTS.sha256: %w", err)
	}
	if len(strings.TrimSpace(string(data))) == 0 {
		return "", errors.New("CONTRACTS.sha256 is empty")
	}
	sum := sha256.Sum256(data)
	return hex.EncodeToString(sum[:]), nil
}

func detectCUEEdgeRev() string {
	info, ok := debug.ReadBuildInfo()
	if !ok {
		return DefaultEdgeRev
	}
	for _, dep := range info.Deps {
		if dep.Path == "cuelang.org/go" {
			if rev := parsePseudoVersionRev(dep.Version); rev != "" {
				return rev
			}
		}
	}
	return DefaultEdgeRev
}

func parsePseudoVersionRev(ver string) string {
	idx := strings.LastIndex(ver, "-")
	if idx == -1 || idx+1 >= len(ver) {
		return ""
	}
	candidate := strings.TrimSuffix(ver[idx+1:], "+incompatible")
	if len(candidate) < 7 || len(candidate) > 40 {
		return ""
	}
	for _, r := range candidate {
		if !((r >= '0' && r <= '9') || (r >= 'a' && r <= 'f')) {
			return ""
		}
	}
	return candidate
}

func extractCUEViolations(err error) []string {
	if err == nil {
		return nil
	}
	errs := cueerrors.Errors(err)
	if len(errs) == 0 {
		return []string{err.Error()}
	}
	seen := make(map[string]struct{}, len(errs))
	out := make([]string, 0, len(errs))
	for _, ce := range errs {
		msg := strings.TrimSpace(ce.Error())
		if msg == "" {
			continue
		}
		if _, exists := seen[msg]; exists {
			continue
		}
		seen[msg] = struct{}{}
		out = append(out, msg)
	}
	if len(out) == 0 {
		return []string{err.Error()}
	}
	return out
}

func requirementIDFromControl(controlID string) string {
	if strings.Contains(controlID, ".") {
		return controlID
	}
	return controlID + ".01"
}

func checkDefinitionValue(name string, v cue.Value) error {
	if !v.Exists() {
		return fmt.Errorf("lookup %s: definition not found", name)
	}
	if err := v.Validate(); err != nil {
		return fmt.Errorf("validate %s: %w", name, err)
	}
	return nil
}

func fileExists(p string) bool {
	info, err := os.Stat(p)
	return err == nil && !info.IsDir()
}
