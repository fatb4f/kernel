package main

import (
	"context"
	"flag"
	"fmt"
	"os"
	"os/signal"
	"path/filepath"
	"strings"
	"syscall"
	"time"

	"github.com/fatb4f/kernel/agy-cue-bridge/internal/evaluator"
	"github.com/fatb4f/kernel/agy-cue-bridge/internal/gemaralog"
	"github.com/fatb4f/kernel/agy-cue-bridge/internal/rpc"
	"github.com/fatb4f/kernel/agy-cue-bridge/internal/telemetry"
)

func main() {
	os.Exit(run(os.Args[1:]))
}

func run(args []string) int {
	fs := flag.NewFlagSet("agy-cue-bridge", flag.ContinueOnError)
	fs.SetOutput(os.Stderr)

	defaultSocket := ""
	if runtimeDir := strings.TrimSpace(os.Getenv("XDG_RUNTIME_DIR")); runtimeDir != "" {
		defaultSocket = filepath.Join(runtimeDir, "agy-cue-bridge.sock")
	}

	transport := fs.String("transport", "stdio", "JSON-RPC transport: stdio | uds")
	socketPath := fs.String("socket", defaultSocket, "Unix domain socket path when --transport=uds (enforces 0600 permissions)")
	contractsDir := fs.String("contracts-dir", "", "Path to kernel contracts root containing CONTRACTS.sha256 and cue.mod/module.cue (default: auto-detect '.' or '..')")
	timeoutMs := fs.Int("timeout-ms", evaluator.DefaultTimeoutMs, "Per-RPC CUE evaluation timeout in milliseconds (capped 10..150)")
	otlpEndpoint := fs.String("otlp-endpoint", "", "Optional non-blocking OTLP HTTP/JSON endpoint (e.g., http://127.0.0.1:4318; disabled when empty)")
	policyID := fs.String("policy-id", gemaralog.DefaultPolicyID, "Gemara Layer 3 policy ID reported in Health and logs")

	if err := fs.Parse(args); err != nil {
		return 2
	}

	effectiveTimeout := evaluator.ClampTimeoutMs(*timeoutMs)
	if *timeoutMs != effectiveTimeout {
		fmt.Fprintf(os.Stderr, "agy-cue-bridge: clamping --timeout-ms=%d to plant_contract.cue bounds [%d..%d] => %dms\n",
			*timeoutMs, evaluator.MinTimeoutMs, evaluator.MaxTimeoutMs, effectiveTimeout)
	}

	emitter := telemetry.NewEmitter(*otlpEndpoint, evaluator.DefaultEdgeRev)
	defer func() {
		flushCtx, cancel := context.WithTimeout(context.Background(), 1*time.Second)
		defer cancel()
		emitter.Close(flushCtx)
	}()

	eval, err := evaluator.New(evaluator.Config{
		ContractsDir:   *contractsDir,
		TimeoutMs:      effectiveTimeout,
		GemaraPolicyID: *policyID,
		OTLPEmitter:    emitter,
	})
	if err != nil {
		fmt.Fprintf(os.Stderr, "agy-cue-bridge: startup failed: %v\n", err)
		return 1
	}

	srv := rpc.NewServer(eval, os.Stderr)

	ctx, stop := signal.NotifyContext(context.Background(), syscall.SIGINT, syscall.SIGTERM)
	defer stop()

	switch strings.ToLower(strings.TrimSpace(*transport)) {
	case "stdio":
		if err := srv.ServeStream(ctx, os.Stdin, os.Stdout); err != nil {
			fmt.Fprintf(os.Stderr, "agy-cue-bridge: stdio server error: %v\n", err)
			return 1
		}
	case "uds":
		if strings.TrimSpace(*socketPath) == "" {
			fmt.Fprintln(os.Stderr, "agy-cue-bridge: --socket is required when --transport=uds (or set XDG_RUNTIME_DIR)")
			return 2
		}
		if err := srv.ServeUDS(ctx, *socketPath); err != nil {
			fmt.Fprintf(os.Stderr, "agy-cue-bridge: uds server error: %v\n", err)
			return 1
		}
	default:
		fmt.Fprintf(os.Stderr, "agy-cue-bridge: unsupported --transport %q (expected stdio | uds)\n", *transport)
		return 2
	}

	return 0
}
