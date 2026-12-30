package evaluator

import (
	"context"
	"crypto/sha256"
	"encoding/hex"
	"encoding/json"
	"fmt"
	"strings"

	"cuelang.org/go/cue"
	cueformat "cuelang.org/go/cue/format"
	cueyaml "cuelang.org/go/encoding/yaml"
)

const (
	TargetPlant            = "plant"
	TargetHostProjection   = "host_projection"
	TargetGeminiProjection = "gemini_projection"
	TargetRelayContract    = "relay_contract"

	FormatJSON = "json"
	FormatYAML = "yaml"
)

var (
	plantContractDefs = []string{
		"#SliceName",
		"#SockPath",
		"#MemLimit",
		"#CueToolchain",
		"#CueBridgeVerdict",
		"#PaneSpec",
		"#StoragePolicy",
		"#Plant",
		"#ShadowPromotionGate",
		"#ObserverController",
		"#Actuators",
		"#WorkstationContract",
	}

	relayContractDefs = []string{
		"#RelayReason",
		"#RelayTargetMode",
		"#RelayReady",
		"#RelayDispatchGate",
	}
)

// ExportConfig implements cue.v1.ExportConfig for plant, host_projection,
// gemini_projection, and relay_contract in json or yaml format.
func (e *Evaluator) ExportConfig(ctx context.Context, params ExportConfigParams) (ExportConfigResult, error) {
	target := strings.TrimSpace(params.Target)
	format := strings.TrimSpace(params.Format)

	switch target {
	case TargetPlant, TargetHostProjection, TargetGeminiProjection, TargetRelayContract:
	default:
		return ExportConfigResult{}, &InvalidParamsError{
			Message: fmt.Sprintf("unsupported export target %q (expected plant | host_projection | gemini_projection | relay_contract)", target),
		}
	}

	switch format {
	case FormatJSON, FormatYAML:
	default:
		return ExportConfigResult{}, &InvalidParamsError{
			Message: fmt.Sprintf("unsupported export format %q (expected json | yaml)", format),
		}
	}

	evalCtx, cancel := context.WithTimeout(ctx, e.timeout)
	defer cancel()

	type exportOutcome struct {
		res ExportConfigResult
		err error
	}

	resCh := make(chan exportOutcome, 1)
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
		res, err := e.exportConfigLocked(target, format)
		resCh <- exportOutcome{res: res, err: err}
	}()

	select {
	case out := <-resCh:
		return out.res, out.err
	case <-evalCtx.Done():
		return ExportConfigResult{}, fmt.Errorf("export config timed out: %w", evalCtx.Err())
	}
}

func (e *Evaluator) exportConfigLocked(target, format string) (ExportConfigResult, error) {
	var val cue.Value
	var err error

	switch target {
	case TargetHostProjection:
		val = e.hostProjVal
	case TargetGeminiProjection:
		val = e.geminiProjVal
	case TargetPlant:
		val, err = e.buildPlantExportValueLocked()
		if err != nil {
			return ExportConfigResult{}, err
		}
	case TargetRelayContract:
		val, err = e.buildRelayExportValueLocked()
		if err != nil {
			return ExportConfigResult{}, err
		}
	default:
		return ExportConfigResult{}, &InvalidParamsError{Message: fmt.Sprintf("unsupported target %q", target)}
	}

	var rendered []byte
	switch format {
	case FormatJSON:
		raw, err := val.MarshalJSON()
		if err != nil {
			return ExportConfigResult{}, fmt.Errorf("marshal %s to json: %w", target, err)
		}
		var pretty any
		if err := json.Unmarshal(raw, &pretty); err != nil {
			return ExportConfigResult{}, fmt.Errorf("re-decode %s json: %w", target, err)
		}
		rendered, err = json.MarshalIndent(pretty, "", "  ")
		if err != nil {
			return ExportConfigResult{}, fmt.Errorf("format %s json: %w", target, err)
		}
	case FormatYAML:
		rendered, err = cueyaml.Encode(val)
		if err != nil {
			return ExportConfigResult{}, fmt.Errorf("encode %s to yaml: %w", target, err)
		}
	}

	content := string(rendered)
	sum := sha256.Sum256(rendered)
	return ExportConfigResult{
		Content: content,
		SHA256:  hex.EncodeToString(sum[:]),
	}, nil
}

type schemaExportEnvelope struct {
	Target         string            `json:"target"`
	Package        string            `json:"package"`
	ContractDigest string            `json:"contract_digest"`
	Defaults       map[string]any    `json:"defaults,omitempty"`
	Definitions    map[string]string `json:"definitions"`
}

func (e *Evaluator) buildPlantExportValueLocked() (cue.Value, error) {
	defs, err := renderDefinitions(e.hostBrainVal, plantContractDefs)
	if err != nil {
		return cue.Value{}, err
	}

	defaults := map[string]any{}
	if v := e.hostBrainVal.LookupPath(cue.ParsePath("#StoragePolicy")); v.Exists() {
		if decoded, err := decodeConcreteCUE(v); err == nil {
			defaults["storage_policy"] = decoded
		}
	}
	if v := e.hostBrainVal.LookupPath(cue.ParsePath("#Actuators")); v.Exists() {
		if decoded, err := decodeConcreteCUE(v); err == nil {
			defaults["actuators"] = decoded
		}
	}
	if v := e.hostBrainVal.LookupPath(cue.ParsePath("#Plant.wezterm")); v.Exists() {
		if decoded, err := decodeConcreteCUE(v); err == nil {
			defaults["wezterm"] = decoded
		}
	}
	if v := e.hostBrainVal.LookupPath(cue.ParsePath("#Plant.services.agy_server")); v.Exists() {
		if decoded, err := decodeConcreteCUE(v); err == nil {
			defaults["agy_server"] = decoded
		}
	}

	env := schemaExportEnvelope{
		Target:         TargetPlant,
		Package:        "plant",
		ContractDigest: e.contractDigest,
		Defaults:       defaults,
		Definitions:    defs,
	}
	val := e.cueCtx.Encode(env)
	if err := val.Err(); err != nil {
		return cue.Value{}, fmt.Errorf("encode plant export: %w", err)
	}
	return val, nil
}

func (e *Evaluator) buildRelayExportValueLocked() (cue.Value, error) {
	defs, err := renderDefinitions(e.hostBrainVal, relayContractDefs)
	if err != nil {
		return cue.Value{}, err
	}
	env := schemaExportEnvelope{
		Target:         TargetRelayContract,
		Package:        "plant",
		ContractDigest: e.contractDigest,
		Definitions:    defs,
	}
	val := e.cueCtx.Encode(env)
	if err := val.Err(); err != nil {
		return cue.Value{}, fmt.Errorf("encode relay_contract export: %w", err)
	}
	return val, nil
}

func renderDefinitions(pkgVal cue.Value, names []string) (map[string]string, error) {
	defs := make(map[string]string, len(names))
	for _, name := range names {
		defVal := pkgVal.LookupPath(cue.ParsePath(name))
		if err := checkDefinitionValue(name, defVal); err != nil {
			return nil, err
		}
		syn := defVal.Syntax(cue.Definitions(true), cue.Optional(true), cue.Raw())
		formatted, err := cueformat.Node(syn, cueformat.Simplify())
		if err != nil {
			return nil, fmt.Errorf("format definition %s: %w", name, err)
		}
		defs[name] = strings.TrimSpace(string(formatted))
	}
	return defs, nil
}

func decodeConcreteCUE(v cue.Value) (any, error) {
	raw, err := v.MarshalJSON()
	if err != nil {
		return nil, err
	}
	var out any
	if err := json.Unmarshal(raw, &out); err != nil {
		return nil, err
	}
	return out, nil
}
