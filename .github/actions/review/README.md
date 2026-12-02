# debian-lsp review action

A composite GitHub Action that runs `debian-lsp check` on a Debian source
tree and posts the resulting diagnostics as PR comments via
[reviewdog](https://github.com/reviewdog/reviewdog).

## Usage

```yaml
name: debian-lsp review

on:
  pull_request:

permissions:
  contents: read
  pull-requests: write
  checks: write

jobs:
  review:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v7
      - uses: jelmer/debian-lsp/.github/actions/review@main
        with:
          reporter: github-pr-review
```

## Inputs

| Input                | Default               | Notes                                                                                   |
| -------------------- | --------------------- | --------------------------------------------------------------------------------------- |
| `paths`              | `debian`              | Files or directories to check. Space-separated.                                         |
| `debian-lsp-version` | `latest`              | Release version to download (without the leading `v`).                                  |
| `reviewdog-version`  | `latest`              | reviewdog version installed by `reviewdog/action-setup`.                                |
| `reporter`           | `github-pr-review`    | One of `github-pr-review`, `github-pr-check`, `github-check`, `local`.                  |
| `level`              | `warning`             | reviewdog reporting level.                                                              |
| `filter-mode`        | `added`               | One of `added`, `diff_context`, `file`, `nofilter`.                                     |
| `fail-level`         | `none`                | Exit code gate. `none` means the job never fails on findings.                           |
| `github-token`       | `${{ github.token }}` | Token used to download the `debian-lsp` release asset and to post review comments.     |

## How it works

1. Installs `reviewdog` via `reviewdog/action-setup`.
2. Downloads the matching `debian-lsp` binary from the GitHub release page.
   Linux `x86_64` and `aarch64` runners are supported.
3. Runs `debian-lsp check --rdjsonl <paths>` and pipes the output to
   `reviewdog -f=rdjsonl`.
