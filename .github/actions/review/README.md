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

The `reporter` input controls where diagnostics end up. `github-pr-review`
posts them as inline review comments on the pull request, `github-pr-check`
and `github-check` surface them under the Checks tab instead of as comments,
and `local` just prints to stdout (useful when running the action by hand).

The `filter-mode` input controls which diagnostics are reported. `added`
only reports findings on lines the PR adds or modifies, `diff_context`
widens that to lines near the diff, `file` reports any finding in a file
the PR touches, and `nofilter` reports everything regardless of the diff.

The `fail-level` input decides when a finding should fail the job. Set it
to `any`, `info`, `warning` or `error` to fail as soon as a diagnostic of
that severity or higher is reported; the default `none` lets the job pass
even when diagnostics are posted.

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
