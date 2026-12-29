# Phase 1.5: `gittuf` Path-Level Signed Git Policy (`kernel/` & `host-brain/`)

Once Phase 1 contracts and CI branch protection are live, [gittuf](https://gittuf.dev/) can layer cryptographic, path-level Git policy enforcement directly inside Git refs (`refs/gittuf/*`) so unauthorized commits or key drift on `kernel/` and `host-brain/` are detected independently of GitHub branch protection.

## Prerequisites
- Install `gittuf` (`go install github.com/gittuf/gittuf@latest` or distribution package).
- Have an SSH signing key (e.g. `~/.ssh/id_ed25519` + `.pub`) or Sigstore/GPG identity configured for `git commit -S`.

## Initialization Recipe (Post-Cutover)

```bash
# 1. Initialize root of trust with your root signing key
gittuf trust init -k ~/.ssh/id_ed25519

# 2. Add your maintainer signing key as a policy key
gittuf trust add-policy-key -k ~/.ssh/id_ed25519 --policy-key ~/.ssh/id_ed25519.pub

# 3. Initialize the primary RSL & policy metadata
gittuf policy init -k ~/.ssh/id_ed25519

# 4. Require maintainer-signed changes on main and critical contract paths
gittuf policy add-rule \
  -k ~/.ssh/id_ed25519 \
  --rule-name protect-main \
  --rule-pattern git:refs/heads/main \
  --authorize-key ~/.ssh/id_ed25519.pub

gittuf policy add-rule \
  -k ~/.ssh/id_ed25519 \
  --rule-name protect-kernel-contracts \
  --rule-pattern file:kernel/* \
  --authorize-key ~/.ssh/id_ed25519.pub

gittuf policy add-rule \
  -k ~/.ssh/id_ed25519 \
  --rule-name protect-host-brain-specs \
  --rule-pattern file:host-brain/* \
  --authorize-key ~/.ssh/id_ed25519.pub

# 5. Stage, apply, record in RSL, and verify
gittuf policy apply
gittuf rsl record main
gittuf verify-ref main
```

## Pushing `gittuf` Metadata
```bash
git push origin refs/gittuf/*
```
In CI (Phase 1.5), add a verification step running `gittuf verify-ref main` after fetching `refs/gittuf/*`.
