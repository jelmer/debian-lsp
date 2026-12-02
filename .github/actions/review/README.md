# debian-lsp review action

A composite GitHub Action that runs `debian-lsp check` on a Debian source
tree and posts the resulting diagnostics as PR comments.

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
    container: debian:unstable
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
