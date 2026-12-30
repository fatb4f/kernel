package rpc

import (
	"bufio"
	"bytes"
	"context"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"net"
	"os"
	"path/filepath"
	"strings"
	"sync"
	"syscall"

	"github.com/fatb4f/kernel/agy-cue-bridge/internal/evaluator"
)

const maxLineBytes = 4 * 1024 * 1024 // 4 MiB safety cap per NDJSON line

var (
	nullID  = json.RawMessage("null")
	umaskMu sync.Mutex
)

// Service defines the evaluator methods served over JSON-RPC 2.0.
type Service interface {
	Health(ctx context.Context) evaluator.HealthResult
	VetTransition(ctx context.Context, params evaluator.VetTransitionParams) evaluator.VetTransitionResult
	EvalPromotion(ctx context.Context, params evaluator.EvalPromotionParams) evaluator.EvalPromotionResult
	ExportConfig(ctx context.Context, params evaluator.ExportConfigParams) (evaluator.ExportConfigResult, error)
}

// Server serves NDJSON JSON-RPC 2.0 requests over stdio or a 0600 Unix Domain Socket.
type Server struct {
	svc    Service
	errOut io.Writer
	errMu  sync.Mutex
}

// NewServer creates a JSON-RPC 2.0 server backed by svc. Diagnostics are written to errOut.
func NewServer(svc Service, errOut io.Writer) *Server {
	if errOut == nil {
		errOut = os.Stderr
	}
	return &Server{
		svc:    svc,
		errOut: errOut,
	}
}

// HandleLine parses and executes a single NDJSON JSON-RPC 2.0 request line.
// It returns (nil, false) only for valid notifications (requests without an "id" field).
func (s *Server) HandleLine(ctx context.Context, line []byte) ([]byte, bool) {
	trimmed := bytes.TrimSpace(line)
	if len(trimmed) == 0 {
		return nil, false
	}

	var req Request
	if err := json.Unmarshal(trimmed, &req); err != nil {
		s.logErr("jsonrpc parse error: %v", err)
		return mustMarshalResponse(Response{
			JSONRPC: JSONRPCVersion,
			ID:      nullID,
			Error: &RPCError{
				Code:    CodeParseError,
				Message: "parse error",
				Data:    err.Error(),
			},
		}), true
	}

	isNotification := len(bytes.TrimSpace(req.ID)) == 0
	respID := req.ID
	if isNotification {
		respID = nullID
	}

	if req.JSONRPC != JSONRPCVersion || strings.TrimSpace(req.Method) == "" {
		s.logErr("jsonrpc invalid request: jsonrpc=%q method=%q", req.JSONRPC, req.Method)
		return mustMarshalResponse(Response{
			JSONRPC: JSONRPCVersion,
			ID:      respID,
			Error: &RPCError{
				Code:    CodeInvalidRequest,
				Message: "invalid request",
			},
		}), true
	}

	resp := s.dispatch(ctx, req, respID)
	if isNotification && resp.Error == nil {
		return nil, false
	}
	return mustMarshalResponse(resp), true
}

func (s *Server) dispatch(ctx context.Context, req Request, respID json.RawMessage) Response {
	switch req.Method {
	case MethodHealth:
		if err := ensureOptionalObjectParams(req.Params); err != nil {
			s.logErr("jsonrpc invalid params for %s: %v", req.Method, err)
			return errorResponse(respID, CodeInvalidParams, "invalid params", err.Error())
		}
		return Response{
			JSONRPC: JSONRPCVersion,
			ID:      respID,
			Result:  s.svc.Health(ctx),
		}

	case MethodVetTransition:
		var params evaluator.VetTransitionParams
		if err := decodeStrictParams(req.Params, &params); err != nil {
			s.logErr("jsonrpc invalid params for %s: %v", req.Method, err)
			return errorResponse(respID, CodeInvalidParams, "invalid params", err.Error())
		}
		res := s.svc.VetTransition(ctx, params)
		return Response{
			JSONRPC: JSONRPCVersion,
			ID:      respID,
			Result:  res,
		}

	case MethodEvalPromotion:
		var params evaluator.EvalPromotionParams
		if err := decodeStrictParams(req.Params, &params); err != nil {
			s.logErr("jsonrpc invalid params for %s: %v", req.Method, err)
			return errorResponse(respID, CodeInvalidParams, "invalid params", err.Error())
		}
		res := s.svc.EvalPromotion(ctx, params)
		return Response{
			JSONRPC: JSONRPCVersion,
			ID:      respID,
			Result:  res,
		}

	case MethodExportConfig:
		var params evaluator.ExportConfigParams
		if err := decodeStrictParams(req.Params, &params); err != nil {
			s.logErr("jsonrpc invalid params for %s: %v", req.Method, err)
			return errorResponse(respID, CodeInvalidParams, "invalid params", err.Error())
		}
		res, err := s.svc.ExportConfig(ctx, params)
		if err != nil {
			var invalidErr *evaluator.InvalidParamsError
			if errors.As(err, &invalidErr) {
				s.logErr("jsonrpc invalid params for %s: %v", req.Method, err)
				return errorResponse(respID, CodeInvalidParams, "invalid params", err.Error())
			}
			s.logErr("jsonrpc internal error for %s: %v", req.Method, err)
			return errorResponse(respID, CodeInternalError, "internal error", err.Error())
		}
		return Response{
			JSONRPC: JSONRPCVersion,
			ID:      respID,
			Result:  res,
		}

	default:
		s.logErr("jsonrpc method not found: %q", req.Method)
		return errorResponse(respID, CodeMethodNotFound, fmt.Sprintf("method not found: %s", req.Method), nil)
	}
}

// ServeStream serves NDJSON JSON-RPC 2.0 requests from r and writes compact NDJSON responses to w.
func (s *Server) ServeStream(ctx context.Context, r io.Reader, w io.Writer) error {
	reader := bufio.NewReaderSize(r, 64*1024)
	writer := bufio.NewWriterSize(w, 64*1024)
	var writeMu sync.Mutex

	writeLine := func(b []byte) error {
		writeMu.Lock()
		defer writeMu.Unlock()
		if _, err := writer.Write(b); err != nil {
			return err
		}
		if err := writer.WriteByte('\n'); err != nil {
			return err
		}
		return writer.Flush()
	}

	for {
		if ctx.Err() != nil {
			return nil
		}
		line, tooLong, readErr := readBoundedLine(reader, maxLineBytes)
		if tooLong {
			s.logErr("jsonrpc parse error: line exceeds %d byte limit", maxLineBytes)
			errBytes := mustMarshalResponse(errorResponse(nullID, CodeParseError, "parse error: request exceeds maximum line size", nil))
			if err := writeLine(errBytes); err != nil {
				return err
			}
			if errors.Is(readErr, io.EOF) {
				return nil
			}
			continue
		}

		if len(bytes.TrimSpace(line)) > 0 {
			if respBytes, ok := s.HandleLine(ctx, line); ok {
				if err := writeLine(respBytes); err != nil {
					return err
				}
			}
		}

		if readErr != nil {
			if errors.Is(readErr, io.EOF) || errors.Is(readErr, net.ErrClosed) || ctx.Err() != nil {
				return nil
			}
			return readErr
		}
	}
}

// ListenUDS creates a Unix Domain Socket listener at socketPath with strict 0600 permissions,
// cleaning up any stale socket file first.
func ListenUDS(socketPath string) (net.Listener, error) {
	socketPath = strings.TrimSpace(socketPath)
	if socketPath == "" {
		return nil, errors.New("uds socket path must not be empty")
	}

	parent := filepath.Dir(socketPath)
	if info, err := os.Stat(parent); err != nil || !info.IsDir() {
		return nil, fmt.Errorf("uds parent directory %q does not exist", parent)
	}

	// Clean up stale socket only if the existing path is actually a Unix socket.
	if info, err := os.Lstat(socketPath); err == nil {
		if info.Mode()&os.ModeSocket == 0 {
			return nil, fmt.Errorf("refusing to remove non-socket path %q", socketPath)
		}
		if err := os.Remove(socketPath); err != nil {
			return nil, fmt.Errorf("remove stale uds socket %q: %w", socketPath, err)
		}
	} else if !os.IsNotExist(err) {
		return nil, fmt.Errorf("stat uds socket %q: %w", socketPath, err)
	}

	// Restrict umask during bind so the socket is created with 0600 from birth (no TOCTOU window).
	umaskMu.Lock()
	oldMask := syscall.Umask(0o177)
	ln, err := net.Listen("unix", socketPath)
	syscall.Umask(oldMask)
	umaskMu.Unlock()
	if err != nil {
		return nil, fmt.Errorf("listen unix %q: %w", socketPath, err)
	}

	if err := os.Chmod(socketPath, 0o600); err != nil {
		_ = ln.Close()
		_ = os.Remove(socketPath)
		return nil, fmt.Errorf("chmod 0600 uds socket %q: %w", socketPath, err)
	}

	info, err := os.Lstat(socketPath)
	if err != nil || info.Mode().Perm() != 0o600 {
		_ = ln.Close()
		_ = os.Remove(socketPath)
		return nil, fmt.Errorf("verify uds socket %q mode 0600 failed", socketPath)
	}

	return ln, nil
}

// ServeUDS binds socketPath with strict 0600 permissions and serves NDJSON JSON-RPC 2.0
// connections until ctx is canceled.
func (s *Server) ServeUDS(ctx context.Context, socketPath string) error {
	ln, err := ListenUDS(socketPath)
	if err != nil {
		return err
	}
	defer func() {
		_ = os.Remove(socketPath)
	}()
	return s.ServeListener(ctx, ln)
}

// ServeListener accepts connections on ln and serves NDJSON JSON-RPC 2.0 until ctx is canceled.
func (s *Server) ServeListener(ctx context.Context, ln net.Listener) error {
	var (
		connMu sync.Mutex
		conns  = make(map[net.Conn]struct{})
		wg     sync.WaitGroup
	)

	go func() {
		<-ctx.Done()
		_ = ln.Close()
		connMu.Lock()
		for c := range conns {
			_ = c.Close()
		}
		connMu.Unlock()
	}()

	for {
		conn, err := ln.Accept()
		if err != nil {
			if ctx.Err() != nil || errors.Is(err, net.ErrClosed) {
				wg.Wait()
				return nil
			}
			s.logErr("uds accept error: %v", err)
			continue
		}

		connMu.Lock()
		if ctx.Err() != nil {
			connMu.Unlock()
			_ = conn.Close()
			wg.Wait()
			return nil
		}
		conns[conn] = struct{}{}
		connMu.Unlock()

		wg.Add(1)
		go func(c net.Conn) {
			defer wg.Done()
			defer func() {
				connMu.Lock()
				delete(conns, c)
				connMu.Unlock()
				_ = c.Close()
			}()
			if err := s.ServeStream(ctx, c, c); err != nil {
				s.logErr("uds stream error: %v", err)
			}
		}(conn)
	}
}

func (s *Server) logErr(format string, args ...any) {
	s.errMu.Lock()
	defer s.errMu.Unlock()
	_, _ = fmt.Fprintf(s.errOut, "agy-cue-bridge: "+format+"\n", args...)
}

func errorResponse(id json.RawMessage, code int, msg string, data any) Response {
	if len(bytes.TrimSpace(id)) == 0 {
		id = nullID
	}
	return Response{
		JSONRPC: JSONRPCVersion,
		ID:      id,
		Error: &RPCError{
			Code:    code,
			Message: msg,
			Data:    data,
		},
	}
}

func mustMarshalResponse(resp Response) []byte {
	b, err := json.Marshal(resp)
	if err != nil {
		fallback, _ := json.Marshal(errorResponse(nullID, CodeInternalError, "response serialization error", err.Error()))
		return fallback
	}
	return b
}

func ensureOptionalObjectParams(raw json.RawMessage) error {
	trimmed := bytes.TrimSpace(raw)
	if len(trimmed) == 0 || bytes.Equal(trimmed, []byte("null")) {
		return nil
	}
	var obj map[string]any
	return json.Unmarshal(trimmed, &obj)
}

func decodeStrictParams(raw json.RawMessage, dst any) error {
	trimmed := bytes.TrimSpace(raw)
	if len(trimmed) == 0 || bytes.Equal(trimmed, []byte("null")) {
		return errors.New("params object is required")
	}
	if trimmed[0] != '{' {
		return errors.New("params must be a JSON object")
	}
	return json.Unmarshal(trimmed, dst)
}

// readBoundedLine reads one newline-delimited record up to limit bytes.
// If a line exceeds limit, it drains until the next newline (or EOF) and reports tooLong=true.
func readBoundedLine(r *bufio.Reader, limit int) ([]byte, bool, error) {
	var buf bytes.Buffer
	tooLong := false
	for {
		chunk, err := r.ReadSlice('\n')
		if !tooLong {
			if buf.Len()+len(chunk) > limit {
				tooLong = true
				buf.Reset()
			} else {
				buf.Write(chunk)
			}
		}
		if errors.Is(err, bufio.ErrBufferFull) {
			continue
		}
		if err != nil {
			return buf.Bytes(), tooLong, err
		}
		return buf.Bytes(), tooLong, nil
	}
}
