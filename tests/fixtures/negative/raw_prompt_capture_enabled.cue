package negative

import "github.com/fatb4f/kernel/kernel/contracts:observerkernel"

invalid_raw_prompts: observerkernel.#TelemetryPlane & {
	engine:              "otel-weaver-v2"
	liveCheckShadow:     true
	zeroGainAuditor:     true
	captureRawPrompts:   true // MUST FAIL: must be false
	quarantineDropAttr:  "agy.synthetic.hypothesis"
	antiRecursionSource: "weaver.live_check"
	registryPaths:       []
	rules:               []
	hypotheses:          []
}
