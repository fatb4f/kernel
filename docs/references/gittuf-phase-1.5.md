# Phase 1.5: `gittuf` Path-Level Signed Git Policy (`kernel/`, `cue.mod/`, & `CONTRACTS.sha256`)

This repository uses [gittuf](https://gittuf.dev/) (`v0.19.0+`) to enforce cryptographic, path-level Git policy inside Git refs (`refs/gittuf/policy` and `refs/gittuf/reference-state-log`) independently of GitHub branch protection.

## Active Policy Rules

| Rule | Protected Namespace | Authorized Principal | Threshold |
| :--- | :--- | :--- | :--- |
| `protect-main` | `git:refs/heads/main` | `fatb4f` | `1` valid SSH signature |
| `protect-kernel-contracts` | `file:kernel/*` | `fatb4f` | `1` valid SSH signature |
| `protect-cue-module` | `file:cue.mod/*` | `fatb4f` | `1` valid SSH signature |
| `protect-contracts-manifest` | `file:CONTRACTS.sha256` | `fatb4f` | `1` valid SSH signature |

## Prerequisites
- Install `gittuf` (`go install github.com/gittuf/gittuf@v0.19.0`).
- Configure repo-local SSH signing (using a dedicated repo signing key or personal Ed25519 key):
  ```bash
  git config gpg.format ssh
  git config user.signingkey ~/.ssh/<signing_key>.pub
  git config commit.gpgsign true
  git config tag.gpgsign true
  ```

## Initialization Recipe (`gittuf v0.19.0`, Existing Repo Onboarding)

When onboarding a repository that already has pre-gittuf commits on `main`, record the pre-policy `main` tip in the RSL before applying path rules so historical commits remain intact without rewriting Git history:

```bash
KEY=~/.ssh/<signing_key>
ALT_PUB=~/.ssh/<secondary_maintainer_key>.pub

# 1. Bootstrap root of trust + empty policy and anchor pre-gittuf main in RSL
gittuf trust init -k "$KEY" --location "https://github.com/fatb4f/kernel" --create-rsl-entry
gittuf trust add-root-key -k "$KEY" --root-key "$ALT_PUB" --create-rsl-entry
gittuf trust add-policy-key -k "$KEY" --policy-key "${KEY}.pub" --create-rsl-entry
gittuf trust add-policy-key -k "$KEY" --policy-key "$ALT_PUB" --create-rsl-entry
gittuf policy init -k "$KEY" --create-rsl-entry
gittuf policy apply --local-only
gittuf rsl record main --local-only

# 2. Register principal and enforce path-level signing rules on all subsequent commits
gittuf policy add-person -k "$KEY" --person-ID fatb4f \
  --public-key "${KEY}.pub" --public-key "$ALT_PUB" --create-rsl-entry

gittuf policy add-rule -k "$KEY" \
  --rule-name protect-main \
  --rule-pattern "git:refs/heads/main" \
  --authorize fatb4f \
  --create-rsl-entry

gittuf policy add-rule -k "$KEY" \
  --rule-name protect-kernel-contracts \
  --rule-pattern "file:kernel/*" \
  --authorize fatb4f \
  --create-rsl-entry

gittuf policy add-rule -k "$KEY" \
  --rule-name protect-cue-module \
  --rule-pattern "file:cue.mod/*" \
  --authorize fatb4f \
  --create-rsl-entry

gittuf policy add-rule -k "$KEY" \
  --rule-name protect-contracts-manifest \
  --rule-pattern "file:CONTRACTS.sha256" \
  --authorize fatb4f \
  --create-rsl-entry

gittuf policy apply --local-only
```

## Routine Maintainer Workflow

After making a signed commit on `main`:

```bash
gittuf rsl record main --local-only
just gittuf-verify
git push --atomic origin main refs/gittuf/policy refs/gittuf/reference-state-log
```

## Verifying a Fresh Clone

```bash
git fetch origin 'refs/gittuf/*:refs/gittuf/*'
just gittuf-verify
```
