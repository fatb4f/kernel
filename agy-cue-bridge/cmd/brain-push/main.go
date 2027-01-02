package main

import (
	"bytes"
	"context"
	"encoding/json"
	"errors"
	"flag"
	"fmt"
	"io"
	"os"
	"os/exec"
	"path/filepath"
	"regexp"
	"strings"
	"time"

	"github.com/fatb4f/kernel/agy-cue-bridge/internal/evaluator"
)

var (
	threadRe  = regexp.MustCompile(`^[A-Za-z0-9_-]{4,128}--[a-z0-9]+(-[a-z0-9]+)*$`)
	projectRe = regexp.MustCompile(`^[a-z0-9]+(-[a-z0-9]+)*(/[a-z0-9]+(-[a-z0-9]+)*)?$`)

	rcloneRateLimitArgs = []string{
		"--drive-skip-gdocs",
		"--tpslimit", "4",
		"--tpslimit-burst", "8",
		"--drive-pacer-min-sleep", "100ms",
		"--retries", "5",
		"--low-level-retries", "10",
		"--retries-sleep", "5s",
	}
)

type outputResult struct {
	Verdict        string   `json:"verdict"`
	ContractDigest string   `json:"contract_digest"`
	Kind           string   `json:"kind"`
	RemoteTarget   string   `json:"remote_target,omitempty"`
	StagedPath     string   `json:"staged_path,omitempty"`
	Applied        bool     `json:"applied"`
	Violations     []string `json:"violations"`
}

func main() {
	os.Exit(run(os.Args[1:], os.Stdout, os.Stderr))
}

func run(args []string, stdout, stderr io.Writer) int {
	fs := flag.NewFlagSet("brain-push", flag.ContinueOnError)
	fs.SetOutput(stderr)

	filePath := fs.String("file", "", "Path to local JSON artifact to validate and push (required)")
	kind := fs.String("kind", evaluator.BrainKindCrossBrainTurn, "Artifact kind: cross_brain_turn | ledger_entry | workspace_binding")
	brain := fs.String("brain", "kernel", "Target brain namespace for turns/entries: kernel | agy (gemini/host rejected)")
	thread := fs.String("thread", "", "Thread directory <thread_id>--<slug> (required for cross_brain_turn/ledger_entry when staging/pushing)")
	project := fs.String("project", "", "Project slug (<slug> or <parent>/<subproject>, max depth 2; required for workspace_binding when staging/pushing)")
	remote := fs.String("remote", "gdrive-kernel:", "rclone remote prefix")
	contractsDir := fs.String("contracts-dir", "", "Path to kernel contracts root (default: auto-detect '.' or '..')")
	stageDir := fs.String("stage-dir", "", "Optional local POSIX stage root")
	rcloneBin := fs.String("rclone-bin", "rclone", "Path to rclone executable")
	dryRun := fs.Bool("dry-run", true, "Validate and print target without staging or invoking rclone")
	apply := fs.Bool("apply", false, "Stage and push validated artifact via rate-limited rclone copyto")
	allowOverwriteBinding := fs.Bool("allow-overwrite-binding", false, "Permit overwriting projects/<slug>/project_index.json (only for --kind workspace_binding)")
	validateOnly := fs.Bool("validate-only", false, "Validate against CUE and guards.go only; do not stage or invoke rclone")

	if err := fs.Parse(args); err != nil {
		return 2
	}

	dryRunExplicit := false
	fs.Visit(func(f *flag.Flag) {
		if f.Name == "dry-run" {
			dryRunExplicit = true
		}
	})

	if strings.TrimSpace(*filePath) == "" {
		fmt.Fprintln(stderr, "brain-push: --file is required")
		return 2
	}

	artifactKind := strings.TrimSpace(*kind)
	switch artifactKind {
	case evaluator.BrainKindCrossBrainTurn, evaluator.BrainKindLedgerEntry, evaluator.BrainKindWorkspaceBinding:
	default:
		fmt.Fprintf(stderr, "brain-push: unsupported --kind %q\n", artifactKind)
		return 2
	}

	if *allowOverwriteBinding && artifactKind != evaluator.BrainKindWorkspaceBinding {
		fmt.Fprintln(stderr, "brain-push: --allow-overwrite-binding is only allowed with --kind workspace_binding")
		return 2
	}

	brainNS := strings.TrimSpace(*brain)
	if artifactKind != evaluator.BrainKindWorkspaceBinding && brainNS != "kernel" && brainNS != "agy" {
		fmt.Fprintf(stderr, "brain-push: --brain %q rejected by single-writer isolation policy (allowed: kernel | agy)\n", brainNS)
		return 2
	}

	if *apply && dryRunExplicit && *dryRun {
		fmt.Fprintln(stderr, "brain-push: cannot combine --apply with --dry-run=true")
		return 2
	}
	doApply := !*validateOnly && (*apply || (dryRunExplicit && !*dryRun))

	payload, err := os.ReadFile(*filePath)
	if err != nil {
		fmt.Fprintf(stderr, "brain-push: read %s: %v\n", *filePath, err)
		return 1
	}

	baseName := filepath.Base(*filePath)
	var relTarget string
	switch artifactKind {
	case evaluator.BrainKindWorkspaceBinding:
		proj := strings.TrimSpace(*project)
		if proj == "" && !*validateOnly {
			fmt.Fprintln(stderr, "brain-push: --project is required for workspace_binding")
			return 2
		}
		if proj != "" {
			if !projectRe.MatchString(proj) {
				fmt.Fprintf(stderr, "brain-push: invalid --project %q\n", proj)
				return 2
			}
			relTarget = filepath.ToSlash(filepath.Join("projects", proj, "project_index.json"))
		}
	default:
		thr := strings.TrimSpace(*thread)
		if thr == "" && !*validateOnly {
			fmt.Fprintf(stderr, "brain-push: --thread is required for %s\n", artifactKind)
			return 2
		}
		if thr != "" {
			if !threadRe.MatchString(thr) {
				fmt.Fprintf(stderr, "brain-push: invalid --thread %q (expected <thread_id>--<slug>)\n", thr)
				return 2
			}
			relTarget = filepath.ToSlash(filepath.Join("brains", brainNS, "threads", thr, baseName))
		}
	}

	eval, err := evaluator.New(evaluator.Config{
		ContractsDir: *contractsDir,
		TimeoutMs:    evaluator.DefaultTimeoutMs,
	})
	if err != nil {
		fmt.Fprintf(stderr, "brain-push: evaluator init failed: %v\n", err)
		return 1
	}

	res := eval.VetBrainArtifact(context.Background(), artifactKind, baseName, payload)
	out := outputResult{
		Verdict:        res.Verdict,
		ContractDigest: res.ContractDigest,
		Kind:           artifactKind,
		Violations:     res.Violations,
	}
	if relTarget != "" {
		out.RemoteTarget = normalizeRemote(*remote) + relTarget
	}

	if res.Verdict != "allow" {
		writeJSON(stdout, out)
		return 1
	}

	if *validateOnly || !doApply {
		writeJSON(stdout, out)
		return 0
	}

	if strings.TrimSpace(*stageDir) != "" {
		staged := filepath.Join(*stageDir, filepath.FromSlash(relTarget))
		if err := stageFile(staged, payload, *allowOverwriteBinding); err != nil {
			out.Verdict = "deny"
			out.Violations = []string{fmt.Sprintf("stage failed: %v", err)}
			writeJSON(stdout, out)
			return 1
		}
		out.StagedPath = staged
	}

	rcloneArgs := []string{"copyto", *filePath, out.RemoteTarget}
	rcloneArgs = append(rcloneArgs, rcloneRateLimitArgs...)
	if !*allowOverwriteBinding {
		rcloneArgs = append(rcloneArgs, "--ignore-existing")
	}

	ctx, cancel := context.WithTimeout(context.Background(), 60*time.Second)
	defer cancel()

	cmd := exec.CommandContext(ctx, *rcloneBin, rcloneArgs...)
	var cmdErrBuf bytes.Buffer
	cmd.Stdout = stderr
	cmd.Stderr = io.MultiWriter(stderr, &cmdErrBuf)
	if err := cmd.Run(); err != nil {
		out.Verdict = "deny"
		msg := strings.TrimSpace(cmdErrBuf.String())
		if msg == "" {
			msg = err.Error()
		}
		out.Violations = []string{fmt.Sprintf("rclone copyto failed: %s", msg)}
		writeJSON(stdout, out)
		return 1
	}

	out.Applied = true
	writeJSON(stdout, out)
	return 0
}

func normalizeRemote(remote string) string {
	r := strings.TrimSpace(remote)
	if r == "" {
		return "gdrive-kernel:"
	}
	if strings.HasSuffix(r, ":") || strings.HasSuffix(r, "/") {
		return r
	}
	return r + "/"
}

func stageFile(dest string, data []byte, allowOverwrite bool) error {
	if err := os.MkdirAll(filepath.Dir(dest), 0o700); err != nil {
		return err
	}
	flags := os.O_WRONLY | os.O_CREATE
	if allowOverwrite {
		flags |= os.O_TRUNC
	} else {
		flags |= os.O_EXCL
	}
	f, err := os.OpenFile(dest, flags, 0o600)
	if err != nil {
		if errors.Is(err, os.ErrExist) {
			return fmt.Errorf("refusing to overwrite existing peer file %s", dest)
		}
		return err
	}
	if _, err := f.Write(data); err != nil {
		_ = f.Close()
		return err
	}
	return f.Close()
}

func writeJSON(w io.Writer, v outputResult) {
	enc := json.NewEncoder(w)
	enc.SetIndent("", "  ")
	_ = enc.Encode(v)
}
