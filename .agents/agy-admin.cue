// Per-workspace agy-admin guard policy (validated by embedded CUE v0.18.1).
// Enforces readonly-only gdrive CLI access post-cutover; all mirrors flow one-way via rclone.
maxSwarmSteps: 80
maxSubagents:  3
gdriveMode:    "readonly-only"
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
