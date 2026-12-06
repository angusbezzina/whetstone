# Governing the atlas

The atlas in this directory is the curated map of how the product works.
It changes only through reviewed pull requests.

## What is here

| File | Who writes it | Reviewed by |
|---|---|---|
| `atlas.toml` | people | the owners of `/.rosetta/` |
| `domains/<id>.toml` | people (agents propose) | that domain's owners (`.github/CODEOWNERS`) |
| `atlas.lock` | `rosetta atlas build` | everyone: a change here is a change to the map |
| `parts.lock.toml` | `rosetta atlas build` | nobody; it lets renames be followed |

## The rules

- `rosetta check` runs on every PR (`.github/workflows/rosetta.yml`) and
  posts one comment with its findings and the map diff.
- A PR that adds an external service, or moves a part to other hosting,
  fails until it records why (`[[why]]`, `[[hosting]]`).
- Other changes to the map warn until `atlas.lock` is rebuilt
  (`rosetta atlas build`) and committed, so reviewers see the new shape.
- Agents may write whys and other content only as `status = "proposed"`.
  A person accepts it with `rosetta atlas accept` while reviewing; agents
  cannot.
- Every night `.github/workflows/rosetta-drift.yml` checks the default
  branch and keeps one issue, labelled `rosetta-drift`, listing any drift.

## Make it binding (branch protection)

In the repository's settings, under **Branches** (or **Rules**), protect the
default branch and turn on:

1. **Require a pull request before merging**, with **Require review from
   Code Owners**.
2. **Require status checks to pass**, adding **rosetta check**.

Or with the GitHub CLI (replace `main` if needed):

```sh
gh api -X PUT "repos/{owner}/{repo}/branches/main/protection" \
  -F required_status_checks[strict]=false \
  -F 'required_status_checks[contexts][]=rosetta check' \
  -F enforce_admins=false \
  -F required_pull_request_reviews[require_code_owner_reviews]=true \
  -F restrictions=null
```

Severities are set in `atlas.toml`:

```toml
[check.severity]
shape = "error"        # make any unrebuilt map change fail
stale = "off"
```
