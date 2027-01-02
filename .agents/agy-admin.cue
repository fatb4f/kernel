// Per-workspace agy-admin guard policy (validated by embedded CUE v0.19.0-edge).
// Enforces readonly-only gdrive CLI access post-cutover and strict MCP router interlock.
maxSwarmSteps:         80
maxSubagents:          3
enableRouterInterlock: true
gdriveMode:            "readonly-only"
blockedCommands: [
	{
		id:       "block-force-push"
		pattern:  "git\\s+push\\b.*(--force|-f\\b|--force-with-lease)"
		decision: "deny"
		reason:   "Force pushes are disallowed in github.com/fatb4f/kernel."
	},
	{
		id:       "block-gdrive-empty-trash"
		pattern:  "gdrive\\s+mutate\\s+empty-trash\\b"
		decision: "deny"
		reason:   "Permanent Google Drive trash emptying is disallowed."
	},
]
