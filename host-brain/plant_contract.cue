package plant

#SliceName: =~"^app-[a-z0-9-]+\\.slice$"
#SockPath:  =~"^/run/user/[0-9]+/.+\\.sock$"
#MemLimit:  =~"^[0-9]+(M|G)$"

#CueToolchain: {
	channel:         "edge"
	edge_rev:        string & =~"^[a-f0-9]{7,40}$"
	bridge_binary:   "agy-cue-bridge"
	transport:       *"stdio" | "uds"
	uds_path?:       #SockPath
	eval_timeout_ms: int & >=10 & <=150
	fail_closed:     true
}

#CueBridgeVerdict: {
	verdict:         "allow" | "deny"
	contract_digest: string
	violations:      [...string]
	if verdict == "allow" {
		violations: []
	}
}

#PaneSpec: {
	role:       "editor" | "agent" | "shell"
	unit_type:  "scope" // Keeps PTY attached to WezTerm local domain
	slice:      #SliceName
	memory_max: #MemLimit
	osc_7501:   bool
	bin:        string
	args:       [...string]
}

#StoragePolicy: {
	code_workspace_fs:      "local_posix" // Git repos stay on local ext4/btrfs; never rclone FUSE
	brain_ledger_mode:      *"systemd_path_rclone_copy" | "rclone_mount_off_hot_path" | "systemd_timer_rclone_copy"
	brain_ledger_mime:      "application/json"
	md_export_engine:       "weaver_jinja2_cue_on_demand"
	hot_path_touches_mount: false
}

#Plant: {
	storage: #StoragePolicy

	wezterm: {
		mux_domain:       "local"
		enable_tab_bar:   false
		osc_7501_hook:    "program-status-changed"
		attention_states: ["blocked", "error"]
		attention_file:   "$XDG_RUNTIME_DIR/wezterm-attention.json"
		keybind_launcher: "just --choose"
	}

	panes: {
		editor: #PaneSpec & {
			role:       "editor"
			slice:      "app-nvim.slice"
			memory_max: "2G"
			osc_7501:   false
			bin:        "nvim"
			args:       ["--listen", #SockPath]
		}
		agent: #PaneSpec & {
			role:       "agent"
			slice:      "app-agy-cli.slice"
			memory_max: "2G"
			osc_7501:   true
			bin:        "agy"
			args:       ["--server"]
		}
	}

	services: {
		agy_server: {
			unit_type:   "service"
			slice:       "app-agy-server.slice"
			memory_high: "4G"
			memory_max:  "6G"
			listen_addr: "127.0.0.1:4400"
			otlp_export: "http://127.0.0.1:4318"
		}
		telemetryd: {
			unit_type:            "service"
			slice:                "app-telemetry.slice"
			memory_high:          "64M"
			memory_max:           "128M"
			grpc_uds:             #SockPath
			otlp_ingest:          "http://127.0.0.1:4318"
			capture_raw_prompts:  false
			quarantine_drop_attr: "agy.synthetic.hypothesis"
			xdg_config_dir:       "$XDG_CONFIG_HOME/telemetryd"
		}
	}
}

#ShadowPromotionGate: {
	rule_id:                  string
	min_soak_samples:         int & >=100
	observed_samples:         int & >=min_soak_samples
	real_traffic_false_pos:   0
	hypotheses_run:           int & >=1
	hypotheses_matched:       hypotheses_run
	synthetic_leaked_to_prod: 0
	eligible_for_promotion:   true
}

#ObserverController: {
	runtime: "rust"
	slice:   "app-telemetry.slice"
	bridge:  #CueToolchain
	watchdogs: {
		max_turns_per_worker: int & <=25
		max_respawns:         int & <=2
		require_cue_verdict:  true
	}
	weaver: {
		pipeline_mode:     "rust_native" // cargo +nightly -Zscript retired
		live_check_shadow: true
		synthetic_emitter: true
		jinja2_md_export:  true
		promotion_gate:    #ShadowPromotionGate
	}
	gemara_hot_path: false // Optional downstream export only via observerd-sync/CI
}

#Actuators: {
	allowed_commands: [
		"app2unit",
		"wezterm cli",
		"nvim --remote",
		"agy-server-rpc",
	]
	fuzzel_dmenu_actions: [
		"jump-blocked-pane",
		"spawn-project-pair",
		"open-in-nvim",
	]
}

#WorkstationContract: {
	schema_version: "1.1.0-edge"
	plant:          #Plant
	controller:     #ObserverController
	actuators:      #Actuators
}
