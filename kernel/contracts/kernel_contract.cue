// External Observer Adaptive Feedback Controller — Domain-Agnostic Kernel Contract
// Toolchain target: cue edge (cuelang.org/go@master)
// Version: 1.1.0-edge
package observerkernel

#SignalKind: "traces" | "metrics" | "logs" | "profiles"

#BrainNamespace: "gemini" | "agy" | "host" | "kernel"

#DefaultRedactedKeys: [
	"gen_ai.prompt",
	"gen_ai.completion",
	"auth.token",
	"authorization",
	"password",
	"api_key",
	"pii.raw",
	...string,
]

// 1. Emitters (Documented APIs & Black-Box Capture Adapters)
#EmitterKind: "documented_api" | "otlp_native" | "black_box_capture" | "manual_portal_ocr"

#Emitter: {
	id:            string
	domain:        string
	kind:          #EmitterKind
	ownership:     "external_uncontrolled" | "internal_controlled"
	signals:       [...#SignalKind]
	weaverGroup?:  string
	schemaSource?: string // OpenAPI, JSON Schema, Protobuf, CUE, or inferred
	readOnly:      bool
	if ownership == "external_uncontrolled" {
		readOnly: true
	}
}

// 2. Policy Ratchet & Adversarial Shadow Mode
#PolicyRule: {
	id:                 string
	origin:             "authored" | "seeded"
	mode:               *"shadow" | "enforce"
	namespace:          string
	antiRecursionGuard: "telemetry.source != \"weaver.live_check\""
	gemaraControlId?:   string // Optional Gemara Layer 2/3 Control or Assessment Requirement ID
	promotedBy?:        string
	if origin == "seeded" && promotedBy == _|_ {
		mode: "shadow"
	}
}

#SyntheticHypothesis: {
	id:          string
	ruleId:      string
	expectation: "must_fire" | "must_ignore"
	quarantineAttrs: {
		"agy.synthetic.hypothesis": true
		"agy.hypothesis.id":        id
	}
	payload: {...}
}

#ShadowPromotionGate: {
	ruleId:                string
	minSoakSamples:        int & >=100
	observedSamples:       int & >=minSoakSamples
	realTrafficFalsePos:   0
	hypothesesRun:         int & >=1
	hypothesesMatched:     hypothesesRun
	syntheticLeakedToProd: 0
	eligibleForPromotion:  true
}

// 3. Three-Layer Invariant Separation
#TelemetryPlane: {
	engine:              "otel-weaver-v2"
	liveCheckShadow:     true
	zeroGainAuditor:     true
	captureRawPrompts:   false
	redactedKeys:        #DefaultRedactedKeys
	quarantineDropAttr:  "agy.synthetic.hypothesis"
	antiRecursionSource: "weaver.live_check"
	registryPaths:       [...string]
	rules:               [...#PolicyRule]
	hypotheses:          [...#SyntheticHypothesis]
}

#EventBus: {
	engine:            "nats_jetstream" | "kafka" | "redpanda"
	topology:          "edge_leaf_to_hub" | "single_node" | "cluster"
	appendOnlyIngress: true
	replayEnabled:     true
	liveCloudMirror:   bool
	traceIdRequired:   true
}

#MaterializedStore: {
	acidEngine:        "postgres" | "sqlite_litestream"
	biEngine:          "duckdb" | "metabase" | "superset"
	idempotencyKeyReq: true
	traceIdCorrelated: true
}

// 4. Enforcement Split
#EnforcementSplit: {
	externalEmitters: {
		mode:           "append_only_eventual_reconciliation"
		exceptionQueue: "daily_exception_queue"
		hotPathLLM:     false
	}
	internalCommands: {
		mode:                "strict_pre_commit_cue_acid"
		requireCueVerdict:   true
		requireHumanConfirm: true
	}
}

// 5. Three-Loop Control Architecture
#CueEvaluatorBridge: {
	channel:       "edge"
	edgeRev?:      string & =~"^[a-f0-9]{7,40}$"
	transport:     *"stdio" | "uds"
	evalTimeoutMs: int & >=10 & <=150
	failClosed:    true
}

#InnerWatchdogLoop: {
	runtime:        "rust" | "go"
	isolatedDomain: true
	selfObserving:  true
	zeroUI:         true
	zeroLLM:        true
	bridge:         #CueEvaluatorBridge
	probes:         [...("otlp_canary" | "live_check_drift" | "heartbeat" | "queue_backpressure" | string)]
	hysteresis: {
		cooldownSeconds: int & >=5
		maxRespawns:     int & >=1 & <=5
	}
}

#A2UIRpcBinding: {
	name:    string
	kind:    "observe_readonly" | "control_gated"
	target:  string
	confirm: bool
	if kind == "control_gated" {
		confirm: true
	}
	if kind == "observe_readonly" {
		confirm: false
	}
}

#SupervisoryA2UILoop: {
	protocolVersion:    "1.0"
	hotPathLLM:         false
	statelessPresenter: true
	metaTelemetry:      *true | bool
	rpcs:               [...#A2UIRpcBinding]
}

#OuterNotebookObserver: {
	platform:         "gemini_notebook"
	actuationAllowed: false
	refreshModel:     "checkpointed_micro_batch"
	maxSources:       int & <=300
	ledgerRoot:       "/External Observer Adaptive Feedback Controller"
	rollingDigests:   [...string]
	outputs:          [...("mind_map" | "drift_review" | "candidate_hypothesis" | "handoff_proposal" | string)]
}

// 6. VCS Boundary, Machine-Readable Ledger & Optional OpenSSF Gemara Projection
#VcsBoundary: {
	sourceOfTruth:   "git_github"
	syncDirection:   "one_way_git_to_drive"
	gitTracked:      [...string]
	privateOnly:     [...string]
	driveOnly:       [...string]
	neverInGit:      [...string]
	codeWorkspaceFs: "local_posix" // Never mount live code/git working dir on rclone FUSE
	brainAccessMode: *"systemd_path_rclone_copy" | "rclone_mount_off_hot_path" | "systemd_timer_rclone_copy"
}

#LedgerFormatSpec: {
	canonicalMime:       "application/json"
	canonicalExtension:  ".json"
	schemaSource:        "otel_semconv_weaver_cue_hybrid"
	markdownRendering:   "on_demand_weaver_jinja2_cue"
	notebookDigestExt:   ".md"
	kernelDiscussionDir: "/External Observer Adaptive Feedback Controller/brains/kernel/threads"
	githubPipeline:      "go_github_conversation_centric"
	mutateKernelOnSync:  false
}

#GemaraProjection: {
	enabled:             bool
	hotPathAllowed:      false     // Watchdog ops remain Layer 4 inside observerd + Weaver V2
	schemaModule:        *"github.com/gemaraproj/gemara" | string
	exportBoundary:      "observerd_sync_or_ci"
	controlCatalogLayer: "layer_2_3"
	evaluationLogLayer:  "layer_5" // #ShadowPromotionGate & Daily Exception Queue rollups
	enforcementLogLayer: "layer_6" // observerd-guard blocks & VetTransition denies
	auditLogLayer:       "layer_7" // Outer Semantic Observer drift reviews
}

// 7. Top-Level Kernel Contract
#ObserverKernel: {
	schemaVersion:    "1.1.0-edge"
	kernelName:       "External Observer Adaptive Feedback Controller"
	domainName:       string
	emitters:         [...#Emitter]
	telemetry:        #TelemetryPlane
	eventBus:         #EventBus
	store:            #MaterializedStore
	enforcement:      #EnforcementSplit
	innerLoop:        #InnerWatchdogLoop
	supervisory:      #SupervisoryA2UILoop
	outerObserver:    #OuterNotebookObserver
	vcsBoundary:      #VcsBoundary
	ledgerFormat:     #LedgerFormatSpec
	gemaraProjection: #GemaraProjection
}
