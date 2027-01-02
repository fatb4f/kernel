package main

import (
	"bytes"
	"encoding/json"
	"os"
	"path/filepath"
	"runtime"
	"strings"
	"testing"
)

func testContractsDir(t *testing.T) string {
	t.Helper()
	_, thisFile, _, ok := runtime.Caller(0)
	if !ok {
		t.Fatal("runtime.Caller failed")
	}
	// cmd/brain-push -> agy-cue-bridge -> kernel repo root
	return filepath.Clean(filepath.Join(filepath.Dir(thisFile), "..", "..", ".."))
}

func writeValidTurn(t *testing.T, dir, name string) string {
	t.Helper()
	p := filepath.Join(dir, name)
	data := `{
		"schema_version": "brain.v1",
		"brain": "kernel",
		"thread_id": "c_example0002",
		"slug": "example-workspace-shared-brain",
		"title": "AGY Proposal",
		"project": "example-workspace",
		"category": "engineering",
		"status": "handoff",
		"updated_at": "2027-01-01T12:40:26-05:00",
		"target_brain": "both",
		"refs": [],
		"artifacts": ["` + name + `"],
		"body": {
			"context_and_goal": "Test brain-push CLI.",
			"decisions_and_outputs": ["Validate before push."],
			"next_actions": []
		},
		"semconv_attrs": {
			"brain.namespace": "kernel",
			"brain.project": "example-workspace",
			"brain.author": "agy",
			"review.turn_kind": "proposal",
			"review.verdict": "approve",
			"review.round": 2,
			"agy.surface": "cli"
		}
	}`
	if err := os.WriteFile(p, []byte(data), 0o600); err != nil {
		t.Fatalf("write turn: %v", err)
	}
	return p
}

func writeStubRclone(t *testing.T, dir string) (binPath, logPath string) {
	t.Helper()
	logPath = filepath.Join(dir, "rclone.args")
	binPath = filepath.Join(dir, "stub-rclone")
	script := "#!/usr/bin/env sh\nprintf '%s\\n' \"$*\" >> " + logPath + "\nexit 0\n"
	if err := os.WriteFile(binPath, []byte(script), 0o700); err != nil {
		t.Fatalf("write stub rclone: %v", err)
	}
	return binPath, logPath
}

func TestRun_ValidateOnlyDryRunAndApply(t *testing.T) {
	tmp := t.TempDir()
	contractsDir := testContractsDir(t)
	turnName := "artifact_20270101-124026_agy_proposal.json"
	turnPath := writeValidTurn(t, tmp, turnName)
	stageDir := filepath.Join(tmp, "stage")
	stubBin, logPath := writeStubRclone(t, tmp)

	// 1. validate-only
	var out, errBuf bytes.Buffer
	code := run([]string{
		"--contracts-dir", contractsDir,
		"--file", turnPath,
		"--validate-only",
	}, &out, &errBuf)
	if code != 0 {
		t.Fatalf("validate-only exit=%d stderr=%s stdout=%s", code, errBuf.String(), out.String())
	}

	// 2. dry-run (default) does not invoke rclone or write stage file
	out.Reset()
	errBuf.Reset()
	code = run([]string{
		"--contracts-dir", contractsDir,
		"--file", turnPath,
		"--thread", "c_example0002--example-workspace-shared-brain",
		"--stage-dir", stageDir,
		"--rclone-bin", stubBin,
	}, &out, &errBuf)
	if code != 0 {
		t.Fatalf("dry-run exit=%d stderr=%s stdout=%s", code, errBuf.String(), out.String())
	}
	var res outputResult
	if err := json.Unmarshal(out.Bytes(), &res); err != nil {
		t.Fatalf("parse output: %v", err)
	}
	if res.Applied || res.Verdict != "allow" {
		t.Fatalf("unexpected dry-run result: %+v", res)
	}
	if _, err := os.Stat(logPath); err == nil {
		t.Fatalf("dry-run must not invoke rclone")
	}

	// 3. apply stages file with 0600 and invokes rclone copyto with --ignore-existing
	out.Reset()
	errBuf.Reset()
	code = run([]string{
		"--contracts-dir", contractsDir,
		"--file", turnPath,
		"--thread", "c_example0002--example-workspace-shared-brain",
		"--stage-dir", stageDir,
		"--rclone-bin", stubBin,
		"--apply",
	}, &out, &errBuf)
	if code != 0 {
		t.Fatalf("apply exit=%d stderr=%s stdout=%s", code, errBuf.String(), out.String())
	}
	argsRaw, err := os.ReadFile(logPath)
	if err != nil {
		t.Fatalf("read stub rclone log: %v", err)
	}
	argsStr := string(argsRaw)
	for _, want := range []string{"copyto", "--drive-skip-gdocs", "--tpslimit 4", "--ignore-existing", "brains/kernel/threads/c_example0002--example-workspace-shared-brain/" + turnName} {
		if !strings.Contains(argsStr, want) {
			t.Fatalf("expected rclone args to contain %q, got: %s", want, argsStr)
		}
	}

	// 4. second apply refuses to overwrite existing staged peer file (O_EXCL)
	out.Reset()
	errBuf.Reset()
	code = run([]string{
		"--contracts-dir", contractsDir,
		"--file", turnPath,
		"--thread", "c_example0002--example-workspace-shared-brain",
		"--stage-dir", stageDir,
		"--rclone-bin", stubBin,
		"--apply",
	}, &out, &errBuf)
	if code != 1 {
		t.Fatalf("expected exit 1 on existing staged file, got %d stdout=%s", code, out.String())
	}
}

func TestRun_IsolationAndGuards(t *testing.T) {
	tmp := t.TempDir()
	contractsDir := testContractsDir(t)
	turnPath := writeValidTurn(t, tmp, "artifact_20270101-124026_agy_proposal.json")

	// Reject writing into gemini brain
	var out, errBuf bytes.Buffer
	if code := run([]string{"--contracts-dir", contractsDir, "--file", turnPath, "--brain", "gemini", "--thread", "c_example0002--example-workspace"}, &out, &errBuf); code != 2 {
		t.Fatalf("expected exit 2 for --brain gemini, got %d", code)
	}

	// Reject --allow-overwrite-binding on cross_brain_turn
	out.Reset()
	errBuf.Reset()
	if code := run([]string{"--contracts-dir", contractsDir, "--file", turnPath, "--allow-overwrite-binding", "--thread", "c_example0002--example-workspace"}, &out, &errBuf); code != 2 {
		t.Fatalf("expected exit 2 for --allow-overwrite-binding on turn, got %d", code)
	}

	// Reject secret key via guards.go
	secretPath := filepath.Join(tmp, "artifact_20270101-124027_agy_proposal.json")
	raw, _ := os.ReadFile(turnPath)
	secretRaw := strings.Replace(string(raw), "artifact_20270101-124026_agy_proposal.json", "artifact_20270101-124027_agy_proposal.json", 1)
	secretRaw = strings.Replace(secretRaw, `"agy.surface": "cli"`, `"agy.surface": "cli", "gen_ai.prompt": "leak"`, 1)
	if err := os.WriteFile(secretPath, []byte(secretRaw), 0o600); err != nil {
		t.Fatal(err)
	}
	out.Reset()
	errBuf.Reset()
	if code := run([]string{"--contracts-dir", contractsDir, "--file", secretPath, "--validate-only"}, &out, &errBuf); code != 1 {
		t.Fatalf("expected exit 1 for secret leak, got %d stdout=%s", code, out.String())
	}
}

func TestRun_WorkspaceBindingDepth2(t *testing.T) {
	tmp := t.TempDir()
	contractsDir := testContractsDir(t)
	stubBin, logPath := writeStubRclone(t, tmp)

	bindingPath := filepath.Join(tmp, "project_index.json")
	bindingJSON := `{
		"schema_version": "brain.workspace.v1",
		"workspace_kind": "subproject",
		"project": "sub-proj",
		"parent_project": "parent-proj",
		"title": "Example Sub-Project",
		"category": "engineering",
		"status": "active",
		"updated_at": "2027-01-01T15:31:00-05:00",
		"shared_brain_uri": "brain://kernel/c_example0002",
		"repos": [{"path": "src/example-local", "role": "local-tooling"}],
		"semconv_attrs": {
			"brain.namespace": "kernel",
			"brain.project": "sub-proj",
			"workspace.kind": "subproject",
			"brain.parent_project": "parent-proj"
		}
	}`
	if err := os.WriteFile(bindingPath, []byte(bindingJSON), 0o600); err != nil {
		t.Fatalf("write binding: %v", err)
	}

	// 2-segment parent/subproject succeeds with --allow-overwrite-binding --apply
	var out, errBuf bytes.Buffer
	code := run([]string{
		"--contracts-dir", contractsDir,
		"--kind", "workspace_binding",
		"--project", "parent-proj/sub-proj",
		"--file", bindingPath,
		"--allow-overwrite-binding",
		"--rclone-bin", stubBin,
		"--apply",
	}, &out, &errBuf)
	if code != 0 {
		t.Fatalf("depth-2 binding apply exit=%d stderr=%s stdout=%s", code, errBuf.String(), out.String())
	}
	var res outputResult
	if err := json.Unmarshal(out.Bytes(), &res); err != nil {
		t.Fatalf("parse output: %v", err)
	}
	wantTarget := "gdrive-kernel:projects/parent-proj/sub-proj/project_index.json"
	if !res.Applied || res.Verdict != "allow" || res.RemoteTarget != wantTarget {
		t.Fatalf("unexpected depth-2 result: %+v (want target %s)", res, wantTarget)
	}
	argsRaw, err := os.ReadFile(logPath)
	if err != nil {
		t.Fatalf("read stub rclone log: %v", err)
	}
	if !strings.Contains(string(argsRaw), wantTarget) {
		t.Fatalf("expected rclone args to contain %q, got: %s", wantTarget, string(argsRaw))
	}

	// 3-segment project path rejected with exit 2
	out.Reset()
	errBuf.Reset()
	if code := run([]string{
		"--contracts-dir", contractsDir,
		"--kind", "workspace_binding",
		"--project", "a/b/c",
		"--file", bindingPath,
	}, &out, &errBuf); code != 2 {
		t.Fatalf("expected exit 2 for depth-3 --project, got %d stderr=%s", code, errBuf.String())
	}
}
